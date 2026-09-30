use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use silkpad_core::recording::{Header, Reader, Writer};
use silkpad_core::stats::{Accumulator, Summary};
use silkpad_core::Frame;
use silkpad_input::Touchpad;

#[derive(Parser)]
#[command(name = "silkpadctl", version, about = "silkpad command-line tool")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List input devices; multitouch touchpads are marked with `*`.
    List {
        /// Show every input device, not only touchpads.
        #[arg(short, long)]
        all: bool,
    },
    /// Print live frames from a touchpad.
    Watch {
        #[arg(short, long)]
        device: Option<PathBuf>,
        /// Print one JSON frame per line instead of the compact view.
        #[arg(long)]
        json: bool,
    },
    /// Record frames to a JSON Lines file. Stop with Ctrl-C.
    Record {
        #[arg(short, long)]
        device: Option<PathBuf>,
        /// Output file (default: recordings/<timestamp>.jsonl).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Free-form description stored in the header.
        #[arg(short, long)]
        note: Option<String>,
        /// Stop automatically after this many seconds.
        #[arg(short = 't', long)]
        duration: Option<f64>,
        /// Grab the device exclusively so the desktop ignores it while recording.
        #[arg(long)]
        grab: bool,
    },
    /// Replay a recording to stdout with its original timing.
    Replay {
        file: PathBuf,
        /// Playback speed multiplier; 0 = as fast as possible.
        #[arg(short, long, default_value_t = 1.0)]
        speed: f64,
        #[arg(long)]
        json: bool,
    },
    /// Summarise a recording (report rate, jitter, contact sizes).
    Stats {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    let handler: extern "C" fn(libc::c_int) = on_signal;
    // SAFETY: the handler only touches an atomic, which is async-signal-safe.
    unsafe {
        libc::signal(libc::SIGINT, handler as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    match Cli::parse().cmd {
        Cmd::List { all } => list(all),
        Cmd::Watch { device, json } => watch(device, json),
        Cmd::Record {
            device,
            out,
            note,
            duration,
            grab,
        } => record(device, out, note, duration, grab),
        Cmd::Replay { file, speed, json } => replay(file, speed, json),
        Cmd::Stats { file, json } => stats(file, json),
    }
}

fn open(device: Option<PathBuf>) -> Result<Touchpad> {
    let path = match device {
        Some(p) => p,
        None => silkpad_input::find_default()?,
    };
    let tp = Touchpad::open(&path)?;
    let g = tp.geometry();
    let i = tp.info();
    eprintln!(
        "{}: {} [{:04x}:{:04x}] {} — {:.0}x{:.0} mm, {} slots",
        path.display(),
        i.name,
        i.vendor,
        i.product,
        i.model.as_deref().unwrap_or("unknown model"),
        g.width_mm(),
        g.height_mm(),
        i.max_slots,
    );
    Ok(tp)
}

/// Drive `on_frame` until Ctrl-C, the deadline, or `on_frame` returns false.
fn run_loop(
    tp: &mut Touchpad,
    deadline: Option<Instant>,
    mut on_frame: impl FnMut(&Frame) -> Result<bool>,
) -> Result<()> {
    install_signal_handlers();
    while !STOP.load(Ordering::SeqCst) {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            break;
        }
        if !tp.wait(Some(Duration::from_millis(100)))? {
            continue;
        }
        for f in tp.read_frames()? {
            if !on_frame(&f)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn list(all: bool) -> Result<()> {
    let devs = silkpad_input::enumerate();
    if devs.is_empty() {
        bail!("no readable input devices (add yourself to the `input` group)");
    }
    for c in devs.iter().filter(|c| all || c.is_touchpad) {
        println!(
            "{} {:<20} {:04x}:{:04x}  {}{}",
            if c.is_touchpad { '*' } else { ' ' },
            c.path.display(),
            c.info.vendor,
            c.info.product,
            c.info.name,
            c.info
                .model
                .as_ref()
                .map(|m| format!("  ({m})"))
                .unwrap_or_default(),
        );
    }
    Ok(())
}

fn compact(f: &Frame, t0: u64) -> String {
    use std::fmt::Write as _;
    let mut s = format!(
        "{:>9.3}s {}f{}",
        f.t_us.saturating_sub(t0) as f64 / 1e6,
        f.finger_count(),
        if f.button { " [CLICK]" } else { "" }
    );
    for c in &f.contacts {
        let _ = write!(
            s,
            "  #{}({:6.1},{:6.1}) {}x{}",
            c.id, c.x, c.y, c.major, c.minor
        );
    }
    if f.resync {
        s.push_str("  <resync>");
    }
    s
}

fn watch(device: Option<PathBuf>, json: bool) -> Result<()> {
    let mut tp = open(device)?;
    let mut t0 = None;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    run_loop(&mut tp, None, |f| {
        let t0 = *t0.get_or_insert(f.t_us);
        if json {
            serde_json::to_writer(&mut out, f)?;
            writeln!(out)?;
        } else {
            writeln!(out, "{}", compact(f, t0))?;
        }
        Ok(true)
    })
}

fn default_recording_path() -> PathBuf {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    PathBuf::from("recordings").join(format!("rec-{secs}.jsonl"))
}

fn record(
    device: Option<PathBuf>,
    out: Option<PathBuf>,
    note: Option<String>,
    duration: Option<f64>,
    grab: bool,
) -> Result<()> {
    let mut tp = open(device)?;
    let path = out.unwrap_or_else(default_recording_path);
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let file = File::create_new(&path).with_context(|| format!("creating {}", path.display()))?;
    let header = Header::new(tp.info().clone(), tp.geometry(), note);
    let mut w = Writer::new(BufWriter::new(file), &header)?;

    if grab {
        tp.grab()?;
        eprintln!("device grabbed: the desktop will not see it until recording stops");
    }
    eprintln!("recording to {} — Ctrl-C to stop", path.display());

    let deadline = duration.map(|s| Instant::now() + Duration::from_secs_f64(s.max(0.0)));
    let mut acc = Accumulator::default();
    let res = run_loop(&mut tp, deadline, |f| {
        w.frame(f)?;
        acc.push(f);
        Ok(true)
    });
    // Always release and flush, even if the loop failed.
    let _ = tp.ungrab();
    w.flush()?;
    res?;

    let s = acc.finish();
    eprintln!("\nwrote {} frames to {}", s.frames, path.display());
    print_summary(&s);
    Ok(())
}

fn open_recording(file: &Path) -> Result<Reader<BufReader<File>>> {
    let f = File::open(file).with_context(|| format!("opening {}", file.display()))?;
    Reader::new(BufReader::new(f)).with_context(|| format!("reading {}", file.display()))
}

fn replay(file: PathBuf, speed: f64, json: bool) -> Result<()> {
    let r = open_recording(&file)?;
    eprintln!(
        "{} ({}){}",
        r.header.device.name,
        r.header.device.model.as_deref().unwrap_or("unknown model"),
        r.header
            .note
            .as_ref()
            .map(|n| format!(" — {n}"))
            .unwrap_or_default()
    );
    install_signal_handlers();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let start = Instant::now();
    let mut t0 = None;
    for f in r {
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let f = f?;
        let t0 = *t0.get_or_insert(f.t_us);
        if speed > 0.0 {
            let due = Duration::from_micros(f.t_us.saturating_sub(t0)).div_f64(speed);
            if let Some(wait) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        if json {
            serde_json::to_writer(&mut out, &f)?;
            writeln!(out)?;
        } else {
            writeln!(out, "{}", compact(&f, t0))?;
        }
    }
    Ok(())
}

fn stats(file: PathBuf, json: bool) -> Result<()> {
    let r = open_recording(&file)?;
    let mut acc = Accumulator::default();
    for f in r {
        acc.push(&f?);
    }
    let s = acc.finish();
    if json {
        println!("{}", serde_json::to_string_pretty(&s)?);
    } else {
        print_summary(&s);
    }
    Ok(())
}

fn print_summary(s: &Summary) {
    let d = |d: &silkpad_core::stats::Distribution| {
        format!(
            "p50 {:.1}  p95 {:.1}  p99 {:.1}  max {:.1}",
            d.p50, d.p95, d.p99, d.max
        )
    };
    println!(
        "frames        {} over {:.1}s ({} touches, {} clicks, {} resyncs)",
        s.frames, s.duration_s, s.touches, s.button_presses, s.resyncs
    );
    println!("report rate   {:.1} Hz while touching", s.active_rate_hz);
    println!("interval ms   {}", d(&s.interval_ms));
    println!(
        "fingers       0:{} 1:{} 2:{} 3:{} 4:{} 5+:{}",
        s.finger_hist[0],
        s.finger_hist[1],
        s.finger_hist[2],
        s.finger_hist[3],
        s.finger_hist[4],
        s.finger_hist[5]
    );
    println!("touch major   {}", d(&s.touch_major));
    println!("touch minor   {}", d(&s.touch_minor));
    println!("x range mm    {:.1} .. {:.1}", s.x_mm.0, s.x_mm.1);
    println!("y range mm    {:.1} .. {:.1}", s.y_mm.0, s.y_mm.1);
}
