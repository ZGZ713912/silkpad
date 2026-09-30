//! silkpad backend daemon.
//!
//! Status: skeleton. Opens the touchpad read-only and logs frame activity.
//! It never grabs the device yet, so running it has no effect on the
//! desktop. Gesture processing (P1) and the IPC server (P2) come next.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use silkpad_input::Touchpad;

#[derive(Parser)]
#[command(name = "silkpadd", version, about = "silkpad backend daemon")]
struct Args {
    /// Touchpad device node (default: auto-detect).
    #[arg(short, long)]
    device: Option<PathBuf>,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args = Args::parse();
    let path = match args.device {
        Some(p) => p,
        None => silkpad_input::find_default()?,
    };
    let mut tp = Touchpad::open(&path)?;
    tracing::info!(
        device = %path.display(),
        model = tp.info().model.as_deref().unwrap_or("unknown"),
        protocol = silkpad_proto::PROTOCOL_VERSION,
        socket = %silkpad_proto::socket_path().display(),
        "silkpadd started (read-only skeleton)"
    );

    let mut prev_fingers = 0;
    loop {
        if !tp.wait(Some(Duration::from_secs(1)))? {
            continue;
        }
        for f in tp.read_frames()? {
            let n = f.finger_count();
            if n != prev_fingers {
                tracing::debug!(fingers = n, t_us = f.t_us, "finger count changed");
                prev_fingers = n;
            }
        }
    }
}
