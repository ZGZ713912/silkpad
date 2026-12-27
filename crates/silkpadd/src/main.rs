//! silkpad backend daemon.
//!
//! Reads calibrated multitouch frames from an Apple Magic Trackpad (or any
//! evdev protocol-B touchpad), runs the pure zero-deadzone scroll / inertia /
//! pointer / multi-finger gesture pipeline, routes output natively to the
//! Hyprland plugin (with automatic uinput fallback), executes rules, and serves
//! a JSON-RPC 2.0 Unix socket API for Quickshell `ii`, `silkpadctl`, and studio.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use clap::Parser;
use silkpad_core::config::{
    Action, Config, GestureTrigger, OutputBackendMode, PinchDirection, SwipeDirection,
};
use silkpad_core::{Frame, OutputEvent, Pipeline};
use silkpad_input::Touchpad;
use silkpad_output::{ActionExecutor, HyprBridge, HyprlandIpc, VirtualPointer};
use silkpad_proto::{
    Call, DaemonStatus, Hello, LiveSnapshot, Notification, RecentGestureEvent, Request, Response,
    PROTOCOL_VERSION,
};

#[derive(Parser)]
#[command(name = "silkpadd", version, about = "silkpad backend daemon")]
struct Args {
    /// Touchpad device node (default: auto-detect).
    #[arg(short, long)]
    device: Option<PathBuf>,

    /// Path to config TOML (default: ~/.config/silkpad/config.toml).
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// Run in observe-only mode without grabbing the hardware device.
    #[arg(long)]
    no_grab: bool,
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    let handler: extern "C" fn(libc::c_int) = on_signal;
    // SAFETY: handler touches only an AtomicBool.
    unsafe {
        libc::signal(libc::SIGINT, handler as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubMode {
    None,
    Frames,
    Live { min_interval_ms: u64 },
}

struct Subscriber {
    id: u64,
    mode: SubMode,
    last_sent: Instant,
    tx: SyncSender<String>,
}

struct SharedState {
    config: Config,
    config_path: PathBuf,
    status: DaemonStatus,
    next_sub_id: u64,
    subs: Vec<Subscriber>,
}

impl SharedState {
    fn broadcast(&mut self, notif: &Notification, is_frame: bool) {
        let Ok(mut payload) = serde_json::to_string(notif) else {
            return;
        };
        payload.push('\n');
        let now = Instant::now();
        self.subs.retain_mut(|sub| {
            let want = match (is_frame, sub.mode) {
                (true, SubMode::Frames) => matches!(notif, Notification::Frame(_)),
                (true, SubMode::Live { min_interval_ms }) => {
                    if !matches!(notif, Notification::Live(_)) {
                        return true;
                    }
                    if now.duration_since(sub.last_sent).as_millis() < u128::from(min_interval_ms) {
                        return true;
                    }
                    sub.last_sent = now;
                    true
                }
                (true, SubMode::None) => false,
                (false, SubMode::Live { .. }) => !matches!(notif, Notification::Frame(_)),
                (false, _) => false,
            };
            if !want {
                return true;
            }
            match sub.tx.try_send(payload.clone()) {
                Ok(()) | Err(mpsc::TrySendError::Full(_)) => true,
                Err(mpsc::TrySendError::Disconnected(_)) => false,
            }
        });
    }

    fn force_live(&mut self, snap: LiveSnapshot) {
        let Ok(mut payload) = serde_json::to_string(&Notification::Live(snap)) else {
            return;
        };
        payload.push('\n');
        let now = Instant::now();
        self.subs.retain_mut(|sub| {
            if !matches!(sub.mode, SubMode::Live { .. }) {
                return true;
            }
            sub.last_sent = now;
            match sub.tx.try_send(payload.clone()) {
                Ok(()) | Err(mpsc::TrySendError::Full(_)) => true,
                Err(mpsc::TrySendError::Disconnected(_)) => false,
            }
        });
    }
}

struct LatencyTracker {
    samples: VecDeque<u64>,
    last_frame_us: Option<u64>,
    intervals_us: VecDeque<u64>,
}

impl LatencyTracker {
    fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(256),
            last_frame_us: None,
            intervals_us: VecDeque::with_capacity(128),
        }
    }

    fn push_latency(&mut self, us: u64) {
        if self.samples.len() >= 256 {
            self.samples.pop_front();
        }
        self.samples.push_back(us);
    }

    fn push_frame_t(&mut self, t_us: u64, has_contacts: bool) {
        if !has_contacts {
            self.last_frame_us = None;
            return;
        }
        if let Some(prev) = self.last_frame_us {
            let dt = t_us.saturating_sub(prev);
            if dt > 500 && dt < 250_000 {
                if self.intervals_us.len() >= 128 {
                    self.intervals_us.pop_front();
                }
                self.intervals_us.push_back(dt);
            }
        }
        self.last_frame_us = Some(t_us);
    }

    fn stats(&self) -> (u64, u64, f64) {
        let (p50, p99) = if self.samples.is_empty() {
            (0, 0)
        } else {
            let mut v: Vec<u64> = self.samples.iter().copied().collect();
            v.sort_unstable();
            let p50 = v[v.len() / 2];
            let p99 = v[((v.len() - 1) as f64 * 0.99).round() as usize];
            (p50, p99)
        };
        let hz = if self.intervals_us.is_empty() {
            0.0
        } else {
            let mean_us =
                self.intervals_us.iter().sum::<u64>() as f64 / self.intervals_us.len() as f64;
            if mean_us > 1.0 {
                1e6 / mean_us
            } else {
                0.0
            }
        };
        (p50, p99, hz)
    }
}

fn monotonic_us() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: valid pointer to timespec.
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    }
    (ts.tv_sec as u64) * 1_000_000 + (ts.tv_nsec as u64) / 1000
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn trigger_label(t: &GestureTrigger) -> String {
    match t {
        GestureTrigger::Swipe { fingers, direction } => {
            format!("{fingers}F Swipe {direction:?}")
        }
        GestureTrigger::Pinch { fingers, direction } => {
            format!("{fingers}F Pinch {direction:?}")
        }
        GestureTrigger::Tap { fingers } => format!("{fingers}F Tap"),
        GestureTrigger::Click { fingers } => format!("{fingers}F Click"),
        GestureTrigger::DoubleTap { fingers } => format!("{fingers}F Double-Tap"),
        GestureTrigger::Hold { fingers } => format!("{fingers}F Hold"),
    }
}

fn action_label(a: &Action) -> String {
    match a {
        Action::WorkspaceSwipe1To1 => "1:1 Workspace Swipe".into(),
        Action::NativePinch => "Native Pinch Zoom".into(),
        Action::HyprlandDispatch { dispatcher, args } => {
            if args.is_empty() {
                format!("Hyprland: {dispatcher}")
            } else {
                format!("Hyprland: {dispatcher} {args}")
            }
        }
        Action::QuickshellIpc {
            target, function, ..
        } => format!("Quickshell: {target}.{function}"),
        Action::KeyCombo { keys } => format!("Keys: {}", keys.join("+")),
        Action::Command { command } => format!("Cmd: {command}"),
        Action::ContinuousVolume => "Volume Scrub".into(),
        Action::ContinuousBrightness => "Brightness Scrub".into(),
        Action::SmartZoom => "Smart Zoom".into(),
        Action::Disabled => "Disabled".into(),
    }
}

fn spawn_ipc_server(shared: Arc<Mutex<SharedState>>) -> Result<PathBuf> {
    let path = silkpad_proto::socket_path();
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    tracing::info!(socket = %path.display(), "IPC JSON-RPC server listening");

    std::thread::Builder::new()
        .name("silkpad-ipc-accept".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                match incoming {
                    Ok(stream) => {
                        let st = Arc::clone(&shared);
                        let _ = std::thread::Builder::new()
                            .name("silkpad-ipc-client".into())
                            .spawn(move || handle_ipc_client(stream, st));
                    }
                    Err(e) => {
                        if STOP.load(Ordering::SeqCst) {
                            break;
                        }
                        tracing::debug!("IPC accept error: {e}");
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        })?;

    Ok(path)
}

fn handle_ipc_client(stream: UnixStream, shared: Arc<Mutex<SharedState>>) {
    let Ok(mut write_stream) = stream.try_clone() else {
        return;
    };
    let (tx, rx) = mpsc::sync_channel::<String>(64);

    // Writer thread ensures notifications & responses serialize cleanly without interleaving.
    let writer_handle = std::thread::Builder::new()
        .name("silkpad-ipc-writer".into())
        .spawn(move || {
            for msg in rx {
                if write_stream.write_all(msg.as_bytes()).is_err() {
                    break;
                }
            }
        })
        .ok();

    let sub_id = {
        let Ok(mut st) = shared.lock() else {
            return;
        };
        st.next_sub_id += 1;
        let id = st.next_sub_id;
        st.subs.push(Subscriber {
            id,
            mode: SubMode::None,
            last_sent: Instant::now() - Duration::from_secs(10),
            tx: tx.clone(),
        });
        id
    };

    let reader = BufReader::new(stream);
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Request = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = Response::err(None, -32700, format!("parse error: {e}"));
                if let Ok(mut s) = serde_json::to_string(&resp) {
                    s.push('\n');
                    let _ = tx.send(s);
                }
                continue;
            }
        };

        let resp = {
            let Ok(mut st) = shared.lock() else {
                break;
            };
            match req.call {
                Call::Hello => Response::ok(
                    req.id,
                    Hello {
                        protocol: PROTOCOL_VERSION,
                        daemon_version: env!("CARGO_PKG_VERSION").into(),
                        device: st.status.device.clone(),
                        geometry: st.status.geometry,
                    },
                ),
                Call::GetStatus => Response::ok(req.id, st.status.clone()),
                Call::GetConfig => Response::ok(req.id, st.config.clone()),
                Call::SetConfig(mut cfg) => {
                    cfg.sanitize();
                    let save_res = silkpad_rules::save_atomic(&st.config_path, &cfg);
                    st.config = *cfg;
                    st.status.enabled = st.config.enabled;
                    let clone = st.config.clone();
                    st.broadcast(&Notification::ConfigChanged(Box::new(clone.clone())), false);
                    match save_res {
                        Ok(()) => Response::ok(req.id, clone),
                        Err(e) => {
                            tracing::warn!("failed to save config: {e}");
                            Response::ok(req.id, clone)
                        }
                    }
                }
                Call::ResetConfig => {
                    let cfg = Config::macos_defaults();
                    let _ = silkpad_rules::save_atomic(&st.config_path, &cfg);
                    st.config = cfg.clone();
                    st.status.enabled = st.config.enabled;
                    st.broadcast(&Notification::ConfigChanged(Box::new(cfg.clone())), false);
                    Response::ok(req.id, cfg)
                }
                Call::SetEnabled { enabled } => {
                    st.config.enabled = enabled;
                    st.status.enabled = enabled;
                    let cfg = st.config.clone();
                    let _ = silkpad_rules::save_atomic(&st.config_path, &cfg);
                    st.broadcast(&Notification::ConfigChanged(Box::new(cfg.clone())), false);
                    Response::ok(req.id, st.status.clone())
                }
                Call::SubscribeFrames => {
                    if let Some(sub) = st.subs.iter_mut().find(|s| s.id == sub_id) {
                        sub.mode = SubMode::Frames;
                    }
                    Response::ok(req.id, serde_json::json!({ "subscribed": "frames" }))
                }
                Call::SubscribeLive { fps } => {
                    let fps = fps.unwrap_or(45).clamp(5, 120);
                    let min_interval_ms = (1000 / u64::from(fps)).max(8);
                    if let Some(sub) = st.subs.iter_mut().find(|s| s.id == sub_id) {
                        sub.mode = SubMode::Live { min_interval_ms };
                    }
                    Response::ok(
                        req.id,
                        serde_json::json!({ "subscribed": "live", "fps": fps }),
                    )
                }
                Call::Unsubscribe => {
                    if let Some(sub) = st.subs.iter_mut().find(|s| s.id == sub_id) {
                        sub.mode = SubMode::None;
                    }
                    Response::ok(req.id, serde_json::json!({ "subscribed": false }))
                }
            }
        };

        if let Ok(mut s) = serde_json::to_string(&resp) {
            s.push('\n');
            if tx.send(s).is_err() {
                break;
            }
        }
    }

    if let Ok(mut st) = shared.lock() {
        st.subs.retain(|s| s.id != sub_id);
    }
    drop(tx);
    if let Some(h) = writer_handle {
        let _ = h.join();
    }
}

struct RuntimeOutput {
    vptr: Option<VirtualPointer>,
    hypr_bridge: Option<HyprBridge>,
    executor: ActionExecutor,
    ws_swipe_active: bool,
    pinch_zoom_accum: f64,
}

impl RuntimeOutput {
    fn new() -> Self {
        let hypr = HyprlandIpc::new();
        let vptr = match VirtualPointer::new() {
            Ok(v) => {
                tracing::info!("uinput virtual pointer ready (\"silkpad virtual pointer\")");
                Some(v)
            }
            Err(e) => {
                tracing::warn!("uinput virtual pointer unavailable ({e})");
                None
            }
        };
        let hypr_bridge = match HyprBridge::bind() {
            Ok(b) => {
                tracing::info!(
                    socket = %silkpad_output::hypr_socket_path().display(),
                    "Hyprland native plugin bridge listening"
                );
                Some(b)
            }
            Err(e) => {
                tracing::warn!("failed to bind Hyprland bridge socket: {e}");
                None
            }
        };
        let executor = ActionExecutor::new(hypr);
        Self {
            vptr,
            hypr_bridge,
            executor,
            ws_swipe_active: false,
            pinch_zoom_accum: 0.0,
        }
    }

    fn hypr_connected(&self) -> bool {
        self.hypr_bridge.as_ref().is_some_and(|b| b.is_connected())
    }

    fn use_hypr(&self, cfg: &Config) -> bool {
        match cfg.output_backend {
            OutputBackendMode::Auto => self.hypr_connected(),
            OutputBackendMode::Hyprland => self.hypr_connected(),
            OutputBackendMode::Uinput => false,
        }
    }

    fn active_backend_name(&self, cfg: &Config) -> String {
        if self.use_hypr(cfg) {
            "hyprland".into()
        } else if self.vptr.is_some() {
            "uinput".into()
        } else {
            "none".into()
        }
    }

    fn emit_events(
        &mut self,
        events: &[OutputEvent],
        cfg: &Config,
        shared: &Arc<Mutex<SharedState>>,
    ) {
        let active_app = self.executor.active_window_class();
        let use_hypr = self.use_hypr(cfg);

        for ev in events {
            match ev {
                OutputEvent::PointerMove { dx, dy } => {
                    let sent = use_hypr
                        && self
                            .hypr_bridge
                            .as_ref()
                            .is_some_and(|b| b.pointer_move(*dx, *dy));
                    if !sent {
                        if let Some(vp) = self.vptr.as_mut() {
                            let _ = vp.move_rel(*dx, *dy);
                        }
                    }
                }
                OutputEvent::PointerButton { button, pressed } => {
                    let sent = use_hypr
                        && self
                            .hypr_bridge
                            .as_ref()
                            .is_some_and(|b| b.pointer_button(*button, *pressed));
                    if !sent {
                        if let Some(vp) = self.vptr.as_mut() {
                            let _ = vp.button(*button, *pressed);
                        }
                    }
                }
                OutputEvent::Scroll { dx, dy, source } => {
                    let sent = use_hypr
                        && self
                            .hypr_bridge
                            .as_ref()
                            .is_some_and(|b| b.scroll(*dx, *dy, *source));
                    if !sent {
                        if let Some(vp) = self.vptr.as_mut() {
                            let _ = vp.scroll(*dx, *dy);
                        }
                    }
                }
                OutputEvent::ScrollStop => {
                    if use_hypr {
                        if let Some(b) = self.hypr_bridge.as_ref() {
                            let _ = b.scroll_stop();
                        }
                    } else if let Some(vp) = self.vptr.as_mut() {
                        vp.reset_scroll_carry();
                    }
                }
                OutputEvent::SwipeBegin { .. } => {
                    self.ws_swipe_active = false;
                    self.executor.reset_scrub();
                }
                OutputEvent::SwipeUpdate {
                    fingers,
                    total_dx,
                    direction,
                    ..
                } => {
                    if silkpad_rules::is_workspace_swipe_1to1(
                        cfg,
                        *fingers,
                        *direction,
                        active_app.as_deref(),
                    ) && use_hypr
                    {
                        if let Some(b) = self.hypr_bridge.as_ref() {
                            if !self.ws_swipe_active {
                                self.ws_swipe_active = b.workspace_swipe_begin();
                            }
                            if self.ws_swipe_active {
                                // CUnifiedWorkspaceSwipeGesture::update(double) takes the
                                // CUMULATIVE pixel offset from begin(), NOT incremental dx!
                                // Map ~85mm travel across Hyprland's ~850px swipe distance (10 px/mm).
                                let sign = if cfg.gestures.natural_swipe {
                                    -1.0
                                } else {
                                    1.0
                                };
                                let cumulative_delta =
                                    *total_dx * 10.0 * cfg.gestures.workspace_swipe_scale * sign;
                                let _ = b.workspace_swipe_update(cumulative_delta);
                            }
                        }
                    }
                }
                OutputEvent::SwipeEnd {
                    fingers,
                    cancelled,
                    committed_direction,
                    velocity_mm_s,
                } => {
                    if self.ws_swipe_active {
                        if let Some(b) = self.hypr_bridge.as_ref() {
                            // For 1:1 Hyprland workspace swipes, let Hyprland's end() decide
                            // commit vs elastic spring-back directly from the live visual offset
                            // (cancel only on mid-gesture reclassification when velocity == 0 and no dir).
                            let hard_cancel = *cancelled
                                && committed_direction.is_none()
                                && *velocity_mm_s == 0.0;
                            let _ = b.workspace_swipe_end(hard_cancel);
                        }
                        self.ws_swipe_active = false;
                        if !*cancelled {
                            if let Some(dir) = committed_direction {
                                record_action_event(
                                    shared,
                                    "workspace_1to1",
                                    "1:1 Workspace Swipe",
                                    &GestureTrigger::Swipe {
                                        fingers: *fingers,
                                        direction: *dir,
                                    },
                                    &Action::WorkspaceSwipe1To1,
                                    *velocity_mm_s,
                                    1.0,
                                );
                            }
                        }
                    } else if !*cancelled {
                        // Fallback workspace switch when Hyprland plugin is not loaded.
                        if let Some(dir) = committed_direction {
                            if silkpad_rules::is_workspace_swipe_1to1(
                                cfg,
                                *fingers,
                                Some(*dir),
                                active_app.as_deref(),
                            ) {
                                let next = match (dir, cfg.gestures.natural_swipe) {
                                    (SwipeDirection::Left, true) => true,
                                    (SwipeDirection::Right, true) => false,
                                    (SwipeDirection::Right, false) => true,
                                    (SwipeDirection::Left, false) => false,
                                    _ => true,
                                };
                                self.executor.fallback_workspace_step(next);
                                record_action_event(
                                    shared,
                                    "workspace_fallback",
                                    "Workspace Switch",
                                    &GestureTrigger::Swipe {
                                        fingers: *fingers,
                                        direction: *dir,
                                    },
                                    &Action::WorkspaceSwipe1To1,
                                    *velocity_mm_s,
                                    1.0,
                                );
                            }
                        }
                    }
                    self.executor.reset_scrub();
                }
                OutputEvent::PinchBegin { fingers } => {
                    self.pinch_zoom_accum = 0.0;
                    if *fingers == 2 && use_hypr {
                        if let Some(b) = self.hypr_bridge.as_ref() {
                            let _ = b.pinch_begin(2);
                        }
                    }
                }
                OutputEvent::PinchUpdate {
                    fingers,
                    dx,
                    dy,
                    scale,
                    delta_scale,
                    rotation_deg,
                } => {
                    if *fingers == 2 {
                        if use_hypr {
                            if let Some(b) = self.hypr_bridge.as_ref() {
                                let _ = b.pinch_update(2, *dx, *dy, *scale, *rotation_deg);
                            }
                        } else {
                            // Smooth fallback zoom steps via Ctrl+Plus / Ctrl+Minus.
                            self.pinch_zoom_accum += *delta_scale;
                            let step = 0.14;
                            while self.pinch_zoom_accum.abs() >= step {
                                let zoom_in = self.pinch_zoom_accum > 0.0;
                                self.pinch_zoom_accum -= if zoom_in { step } else { -step };
                                self.executor.pinch_zoom_step(zoom_in);
                            }
                        }
                    }
                }
                OutputEvent::PinchEnd {
                    fingers,
                    cancelled,
                    final_scale,
                    direction,
                } => {
                    if *fingers == 2 {
                        if use_hypr {
                            if let Some(b) = self.hypr_bridge.as_ref() {
                                let _ = b.pinch_end(*cancelled);
                            }
                        }
                        if let Some(dir) = direction {
                            record_action_event(
                                shared,
                                "2f_pinch_zoom",
                                "Pinch to Zoom",
                                &GestureTrigger::Pinch {
                                    fingers: 2,
                                    direction: *dir,
                                },
                                &Action::NativePinch,
                                0.0,
                                *final_scale,
                            );
                        }
                    }
                }
                OutputEvent::ContinuousGestureDelta { trigger, delta } => {
                    if let Some(rule) =
                        silkpad_rules::match_rule(cfg, trigger, active_app.as_deref())
                    {
                        if matches!(
                            rule.action,
                            Action::ContinuousVolume | Action::ContinuousBrightness
                        ) {
                            self.executor.scrub(&rule.action, *delta);
                        }
                    }
                }
                OutputEvent::GestureTriggered {
                    trigger,
                    velocity_mm_s,
                    scale,
                } => {
                    if let Some(rule) =
                        silkpad_rules::match_rule(cfg, trigger, active_app.as_deref())
                    {
                        if !matches!(
                            rule.action,
                            Action::WorkspaceSwipe1To1
                                | Action::ContinuousVolume
                                | Action::ContinuousBrightness
                                | Action::NativePinch
                                | Action::Disabled
                        ) {
                            tracing::info!(
                                rule = %rule.name,
                                trigger = %trigger_label(trigger),
                                action = %action_label(&rule.action),
                                app = active_app.as_deref().unwrap_or("*"),
                                "gesture triggered"
                            );
                            self.executor.execute(&rule.action);
                            record_action_event(
                                shared,
                                &rule.id,
                                &rule.name,
                                trigger,
                                &rule.action,
                                *velocity_mm_s,
                                *scale,
                            );
                        }
                    } else if let GestureTrigger::Pinch {
                        fingers: 4,
                        direction: PinchDirection::In,
                    } = trigger
                    {
                        tracing::debug!("unmatched 4f pinch in");
                    }
                }
            }
        }
    }
}

fn record_action_event(
    shared: &Arc<Mutex<SharedState>>,
    rule_id: &str,
    rule_name: &str,
    trigger: &GestureTrigger,
    action: &Action,
    velocity_mm_s: f64,
    scale: f64,
) {
    let ev = RecentGestureEvent {
        t_ms: unix_ms(),
        rule_id: rule_id.into(),
        rule_name: rule_name.into(),
        trigger_label: trigger_label(trigger),
        action_label: action_label(action),
        velocity_mm_s,
        scale,
    };
    if let Ok(mut st) = shared.lock() {
        st.status.recent_events.insert(0, ev.clone());
        st.status.recent_events.truncate(20);
        st.broadcast(&Notification::ActionEvent(ev), false);
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    install_signal_handlers();

    let args = Args::parse();
    let config_path = args
        .config
        .unwrap_or_else(silkpad_rules::default_config_path);
    let config = match silkpad_rules::load_or_default(&config_path) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(
                path = %config_path.display(),
                "failed to load config ({e}), using macOS defaults"
            );
            Config::macos_defaults()
        }
    };
    if !config_path.exists() {
        let _ = silkpad_rules::save_atomic(&config_path, &config);
    }

    let shared = Arc::new(Mutex::new(SharedState {
        config: config.clone(),
        config_path: config_path.clone(),
        status: DaemonStatus {
            daemon_version: env!("CARGO_PKG_VERSION").into(),
            enabled: config.enabled,
            active_backend: "none".into(),
            ..Default::default()
        },
        next_sub_id: 0,
        subs: Vec::new(),
    }));

    let ipc_sock_path = spawn_ipc_server(Arc::clone(&shared))?;
    let mut output = RuntimeOutput::new();
    let mut latency = LatencyTracker::new();

    tracing::info!(
        config = %config_path.display(),
        protocol = PROTOCOL_VERSION,
        no_grab = args.no_grab,
        "silkpadd started"
    );

    while !STOP.load(Ordering::SeqCst) {
        let dev_path = match &args.device {
            Some(p) => p.clone(),
            None => match silkpad_input::find_default() {
                Ok(p) => p,
                Err(_) => {
                    if let Ok(mut st) = shared.lock() {
                        st.status.device = None;
                        st.status.device_path = None;
                        st.status.grabbed = false;
                        st.status.hypr_plugin_connected = output.hypr_connected();
                        st.status.active_backend = output.active_backend_name(&st.config);
                    }
                    std::thread::sleep(Duration::from_millis(1200));
                    continue;
                }
            },
        };

        let mut tp = match Touchpad::open(&dev_path) {
            Ok(t) => t,
            Err(e) => {
                tracing::debug!(path = %dev_path.display(), "open failed: {e}");
                std::thread::sleep(Duration::from_millis(1200));
                continue;
            }
        };

        tracing::info!(
            device = %dev_path.display(),
            model = tp.info().model.as_deref().unwrap_or("generic"),
            width_mm = format!("{:.0}", tp.geometry().width_mm()),
            height_mm = format!("{:.0}", tp.geometry().height_mm()),
            "touchpad connected"
        );

        let mut pipeline = Pipeline::new(tp.geometry());
        let mut last_state_str = String::new();
        let mut last_fingers: usize = 0;

        {
            let Ok(mut st) = shared.lock() else {
                break;
            };
            st.status.device_path = Some(dev_path.display().to_string());
            st.status.device = Some(tp.info().clone());
            st.status.geometry = Some(tp.geometry());
            st.status.hypr_plugin_connected = output.hypr_connected();
            st.status.active_backend = output.active_backend_name(&st.config);
            let status_clone = st.status.clone();
            st.broadcast(&Notification::StatusChanged(Box::new(status_clone)), false);
        }

        while !STOP.load(Ordering::SeqCst) {
            let cfg = {
                let Ok(st) = shared.lock() else {
                    break;
                };
                st.config.clone()
            };

            let want_grab = cfg.enabled && cfg.grab_device && !args.no_grab;
            if want_grab && !tp.is_grabbed() {
                match tp.grab() {
                    Ok(()) => tracing::info!("grabbed touchpad exclusively"),
                    Err(e) => tracing::warn!("failed to grab touchpad: {e}"),
                }
            } else if !want_grab && tp.is_grabbed() {
                let reset_evs = pipeline.reset();
                output.emit_events(&reset_evs, &cfg, &shared);
                let _ = tp.ungrab();
                tracing::info!("released touchpad grab");
            }

            let timeout = if pipeline.needs_timer_tick() {
                Duration::from_millis(8)
            } else {
                Duration::from_millis(60)
            };

            let ready = match tp.wait(Some(timeout)) {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!("touchpad disconnected ({e}); waiting for reconnect");
                    break;
                }
            };

            let mut last_frame: Option<Frame> = None;

            if ready {
                let frames = match tp.read_frames() {
                    Ok(fs) => fs,
                    Err(e) => {
                        tracing::warn!("touchpad read error ({e}); waiting for reconnect");
                        break;
                    }
                };
                for f in frames {
                    let start = Instant::now();
                    latency.push_frame_t(f.t_us, !f.contacts.is_empty());
                    let evs = pipeline.process(&f, &cfg);
                    if cfg.enabled && !args.no_grab {
                        output.emit_events(&evs, &cfg, &shared);
                    }
                    latency.push_latency(start.elapsed().as_micros() as u64);

                    if let Ok(mut st) = shared.lock() {
                        st.broadcast(&Notification::Frame(f.clone()), true);
                    }
                    last_frame = Some(f);
                }
            }

            if pipeline.needs_timer_tick() {
                let tick_evs = pipeline.tick(monotonic_us(), &cfg);
                if cfg.enabled && !args.no_grab && !tick_evs.is_empty() {
                    output.emit_events(&tick_evs, &cfg, &shared);
                }
            }

            let gstatus = pipeline.status();
            let (p50, p99, hz) = latency.stats();
            let active_app = output.executor.active_window_class();
            let hypr_ok = output.hypr_connected();
            let backend = output.active_backend_name(&cfg);
            let state_changed = gstatus.state != last_state_str
                || last_frame
                    .as_ref()
                    .is_some_and(|f| f.contacts.len() != last_fingers);

            if let Ok(mut st) = shared.lock() {
                st.status.grabbed = tp.is_grabbed();
                st.status.enabled = cfg.enabled;
                st.status.hypr_plugin_connected = hypr_ok;
                st.status.active_backend = backend.clone();
                st.status.active_app = active_app.clone();
                st.status.active_rate_hz = hz;
                st.status.latency_p50_us = p50;
                st.status.latency_p99_us = p99;
                st.status.gesture = gstatus.clone();

                if let Some(frame) = last_frame {
                    last_fingers = frame.contacts.len();
                    let snap = LiveSnapshot {
                        frame,
                        gesture: gstatus.clone(),
                        active_app,
                        active_backend: backend,
                        hypr_plugin_connected: hypr_ok,
                        grabbed: tp.is_grabbed(),
                        enabled: cfg.enabled,
                        active_rate_hz: hz,
                        latency_p50_us: p50,
                    };
                    if state_changed {
                        st.force_live(snap);
                    } else {
                        st.broadcast(&Notification::Live(snap), true);
                    }
                } else if state_changed {
                    let snap = LiveSnapshot {
                        frame: Frame::default(),
                        gesture: gstatus.clone(),
                        active_app,
                        active_backend: backend,
                        hypr_plugin_connected: hypr_ok,
                        grabbed: tp.is_grabbed(),
                        enabled: cfg.enabled,
                        active_rate_hz: hz,
                        latency_p50_us: p50,
                    };
                    st.force_live(snap);
                }
            }
            last_state_str = gstatus.state;
        }

        // Release cleanly on disconnect or shutdown.
        let cfg = shared.lock().map(|s| s.config.clone()).unwrap_or_default();
        let reset_evs = pipeline.reset();
        output.emit_events(&reset_evs, &cfg, &shared);
        let _ = tp.ungrab();
    }

    let _ = std::fs::remove_file(&ipc_sock_path);
    tracing::info!("silkpadd stopped cleanly");
    Ok(())
}
