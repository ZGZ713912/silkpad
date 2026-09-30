//! Opening and reading real evdev devices.

use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use evdev::raw_stream::RawDevice;
use evdev::{AbsoluteAxisCode, KeyCode, PropType};
use silkpad_core::recording::DeviceInfo;
use silkpad_core::{AxisRange, Frame, Geometry};

use crate::mt::{self, MtState, Step};
use crate::profile;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Open {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0}: not a multitouch touchpad (needs ABS_MT_POSITION_X/Y, ABS_MT_TRACKING_ID, ABS_MT_SLOT)")]
    NotTouchpad(PathBuf),
    #[error("no supported touchpad found (is your user in the `input` group?)")]
    NoneFound,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Summary of a device as seen during enumeration.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: PathBuf,
    pub info: DeviceInfo,
    pub is_touchpad: bool,
}

fn is_mt_touchpad(dev: &RawDevice) -> bool {
    let Some(abs) = dev.supported_absolute_axes() else {
        return false;
    };
    let mt = [
        AbsoluteAxisCode::ABS_MT_SLOT,
        AbsoluteAxisCode::ABS_MT_POSITION_X,
        AbsoluteAxisCode::ABS_MT_POSITION_Y,
        AbsoluteAxisCode::ABS_MT_TRACKING_ID,
    ]
    .iter()
    .all(|c| abs.contains(*c));
    // Touchscreens are INPUT_PROP_DIRECT; we only want indirect pointers.
    mt && !dev.properties().contains(PropType::DIRECT)
}

fn info_of(dev: &RawDevice, max_slots: u8) -> DeviceInfo {
    let id = dev.input_id();
    DeviceInfo {
        name: dev.name().unwrap_or("").to_string(),
        bus: id.bus_type().0,
        vendor: id.vendor(),
        product: id.product(),
        model: profile::lookup(id.vendor(), id.product()).map(|p| p.model.to_string()),
        max_slots,
    }
}

/// All readable `/dev/input/event*` devices, touchpads first, sorted by path.
pub fn enumerate() -> Vec<Candidate> {
    let mut out: Vec<Candidate> = evdev::raw_stream::enumerate()
        .map(|(path, dev)| Candidate {
            is_touchpad: is_mt_touchpad(&dev),
            info: info_of(&dev, 0),
            path,
        })
        .collect();
    out.sort_by(|a, b| {
        b.is_touchpad.cmp(&a.is_touchpad).then_with(|| {
            let n = |p: &Path| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("event"))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(u32::MAX)
            };
            n(&a.path).cmp(&n(&b.path))
        })
    });
    out
}

/// Pick a device: prefer a known profile, otherwise the first touchpad.
pub fn find_default() -> Result<PathBuf, Error> {
    let all: Vec<_> = enumerate().into_iter().filter(|c| c.is_touchpad).collect();
    all.iter()
        .find(|c| c.info.model.is_some())
        .or_else(|| all.first())
        .map(|c| c.path.clone())
        .ok_or(Error::NoneFound)
}

pub struct Touchpad {
    dev: RawDevice,
    path: PathBuf,
    info: DeviceInfo,
    geometry: Geometry,
    state: MtState,
    grabbed: bool,
    pending: std::collections::VecDeque<Frame>,
}

// --- raw ioctls not wrapped by the evdev crate -------------------------------

const fn ioc(dir: libc::c_ulong, nr: libc::c_ulong, size: usize) -> libc::c_ulong {
    // Generic Linux _IOC layout (x86, arm, riscv). 'E' == 0x45.
    (dir << 30) | ((size as libc::c_ulong) << 16) | (0x45 << 8) | nr
}
const IOC_WRITE: libc::c_ulong = 1;
const IOC_READ: libc::c_ulong = 2;

fn set_monotonic_clock(fd: i32) -> std::io::Result<()> {
    let clk: libc::c_int = libc::CLOCK_MONOTONIC;
    let req = ioc(IOC_WRITE, 0xa0, std::mem::size_of::<libc::c_int>());
    // SAFETY: EVIOCSCLOCKID reads one c_int from the pointer.
    let r = unsafe { libc::ioctl(fd, req as _, &clk as *const libc::c_int) };
    if r < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// EVIOCGMTSLOTS: returns one value per slot for `code`.
fn get_mt_slots(fd: i32, code: u16, n: usize) -> std::io::Result<Vec<i32>> {
    let mut buf = vec![0i32; n + 1];
    buf[0] = i32::from(code);
    let bytes = buf.len() * std::mem::size_of::<i32>();
    let req = ioc(IOC_READ, 0x0a, bytes);
    // SAFETY: the kernel writes at most `bytes` bytes into `buf`.
    let r = unsafe { libc::ioctl(fd, req as _, buf.as_mut_ptr()) };
    if r < 0 {
        return Err(std::io::Error::last_os_error());
    }
    buf.remove(0);
    Ok(buf)
}

// -----------------------------------------------------------------------------

impl Touchpad {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref().to_path_buf();
        let dev = RawDevice::open(&path).map_err(|source| Error::Open {
            path: path.clone(),
            source,
        })?;
        if !is_mt_touchpad(&dev) {
            return Err(Error::NotTouchpad(path));
        }

        let mut x = None;
        let mut y = None;
        let mut slots = 1;
        for (code, ai) in dev.get_absinfo()? {
            let r = AxisRange {
                min: ai.minimum(),
                max: ai.maximum(),
                resolution: ai.resolution(),
            };
            match code {
                AbsoluteAxisCode::ABS_MT_POSITION_X => x = Some(r),
                AbsoluteAxisCode::ABS_MT_POSITION_Y => y = Some(r),
                AbsoluteAxisCode::ABS_MT_SLOT => slots = (ai.maximum() + 1).clamp(1, 64) as usize,
                _ => {}
            }
        }
        let (Some(x), Some(y)) = (x, y) else {
            return Err(Error::NotTouchpad(path));
        };

        let id = dev.input_id();
        let hint = profile::lookup(id.vendor(), id.product())
            .map(|p| p.size_hint_mm)
            .unwrap_or(profile::GENERIC_SIZE_HINT_MM);
        let geometry = Geometry {
            x,
            y,
            flip_y: false,
            size_hint_mm: (f64::from(hint.0), f64::from(hint.1)),
        };

        if let Err(e) = set_monotonic_clock(dev.as_raw_fd()) {
            tracing::warn!("EVIOCSCLOCKID failed, timestamps use CLOCK_REALTIME: {e}");
        }

        let info = info_of(&dev, slots as u8);
        let mut tp = Self {
            dev,
            path,
            info,
            geometry,
            state: MtState::new(geometry, slots),
            grabbed: false,
            pending: Default::default(),
        };
        // Fingers may already be on the surface when we open the device.
        tp.resync()?;
        Ok(tp)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }
    pub fn is_grabbed(&self) -> bool {
        self.grabbed
    }

    /// Take exclusive access so libinput stops seeing the device.
    ///
    /// The kernel releases the grab automatically when the fd is closed,
    /// including when the process crashes, so a stuck grab is impossible.
    pub fn grab(&mut self) -> Result<(), Error> {
        if !self.grabbed {
            self.dev.grab()?;
            self.grabbed = true;
        }
        Ok(())
    }

    pub fn ungrab(&mut self) -> Result<(), Error> {
        if self.grabbed {
            self.dev.ungrab()?;
            self.grabbed = false;
        }
        Ok(())
    }

    fn resync(&mut self) -> Result<(), Error> {
        let fd = self.dev.as_raw_fd();
        let n = self.state.num_slots();
        let mut per_code = Vec::with_capacity(mt::SLOT_CODES.len());
        for code in mt::SLOT_CODES {
            per_code.push((code, get_mt_slots(fd, code, n)?));
        }
        let abs = self.dev.get_abs_state()?;
        let current = abs[AbsoluteAxisCode::ABS_MT_SLOT.0 as usize].value;
        let button = self.dev.get_key_state()?.contains(KeyCode::BTN_LEFT);
        self.state.resync(per_code, current, button);
        Ok(())
    }

    /// Wait up to `timeout` for input. `Ok(false)` means timeout.
    pub fn wait(&self, timeout: Option<Duration>) -> Result<bool, Error> {
        if !self.pending.is_empty() {
            return Ok(true);
        }
        let mut pfd = libc::pollfd {
            fd: self.dev.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.map_or(-1, |d| d.as_millis().min(i32::MAX as u128) as i32);
        // SAFETY: single valid pollfd.
        let r = unsafe { libc::poll(&mut pfd, 1, ms) };
        if r < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(e.into());
        }
        if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe).into());
        }
        Ok(r > 0)
    }

    /// Read available events and return completed frames.
    ///
    /// Blocks if nothing is available; call [`Touchpad::wait`] first for a
    /// cancellable loop.
    pub fn read_frames(&mut self) -> Result<Vec<Frame>, Error> {
        let mut out: Vec<Frame> = self.pending.drain(..).collect();
        let mut need_resync = None;
        for ev in self.dev.fetch_events()? {
            let t_us = ev
                .timestamp()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_micros() as u64)
                .unwrap_or(0);
            match self
                .state
                .feed(ev.event_type().0, ev.code(), ev.value(), t_us)
            {
                Step::Pending => {}
                Step::Frame(f) => out.push(f),
                Step::NeedResync => need_resync = Some(t_us),
            }
        }
        if let Some(t) = need_resync {
            tracing::debug!("SYN_DROPPED, resyncing");
            self.resync()?;
            out.push(self.state.snapshot(t));
        }
        Ok(out)
    }
}
