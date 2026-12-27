#![windows_subsystem = "windows"]

mod decoder;
mod identity;
mod logging;
mod pairing;
mod renderer;
mod state;
mod ui;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rust_airplay::Config;
use rust_airplay::server::PinMode;
use tokio::sync::oneshot;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

use crate::renderer::DesktopRenderer;
use crate::state::{MSG_SERVER_FAILED, SharedState};

fn main() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let debug = std::env::var_os("AIRPLAY_RECEIVER_DEBUG").is_some_and(|value| value != "0")
        || std::env::args_os().any(|argument| argument == "--debug");
    let log_path = exe_dir.join("airplay-receiver.log");
    let log_opened = logging::init(&log_path, debug);
    log::info!("starting airplay-receiver {}", env!("CARGO_PKG_VERSION"));

    if let Err(error) = run(&exe_dir) {
        log::error!("startup failed: {error}");
        let detail = if log_opened {
            format!("{error}\n\nDetails were written to {}", log_path.display())
        } else {
            error
        };
        ui::error_box(&detail);
        std::process::exit(1);
    }
}

fn run(exe_dir: &Path) -> Result<(), String> {
    let _instance = acquire_single_instance()?;
    let code = pairing::generate_code()
        .map_err(|error| format!("cannot generate pairing code: {error}"))?;
    let seed = identity::load_or_create_seed(&exe_dir.join("airplay-receiver.state"))?;
    let receiver_name = ui::computer_name();
    log::info!("advertising as {receiver_name:?}, pairing code {code}");

    let shared = Arc::new(SharedState::new(receiver_name.clone(), code.clone()));
    ui::init(Arc::clone(&shared))?;

    let mut config = Config::new(
        receiver_name,
        seed,
        Arc::new(DesktopRenderer::new(Arc::clone(&shared))),
    );
    config.pin = PinMode::Disabled;
    config.password = Some(code);
    config.on_pin = None;
    let trace_path =
        std::env::temp_dir().join(format!("airplay-receiver-{}.trace", std::process::id()));
    let _ = std::fs::remove_file(&trace_path);
    config.trace_log = Some(trace_path.clone());

    let watcher_stop = Arc::new(AtomicBool::new(false));
    let watcher = pairing::spawn_prompt_watcher(
        trace_path.clone(),
        Arc::clone(&shared),
        Arc::clone(&watcher_stop),
    )
    .map_err(|error| format!("cannot start pairing prompt watcher: {error}"))?;

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let receiver_shared = Arc::clone(&shared);
    let receiver = std::thread::Builder::new()
        .name("airplay-receiver".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    *lock(&receiver_shared.server_error) =
                        Some(format!("cannot start the async runtime: {error}"));
                    receiver_shared.post(MSG_SERVER_FAILED, 0);
                    return;
                }
            };
            let result = runtime.block_on(rust_airplay::serve(config, async move {
                let _ = shutdown_rx.await;
            }));
            match result {
                Ok(()) => log::info!("receiver stopped"),
                Err(error) => {
                    *lock(&receiver_shared.server_error) = Some(error.to_string());
                    receiver_shared.post(MSG_SERVER_FAILED, 0);
                }
            }
        })
        .map_err(|error| format!("cannot start the receiver thread: {error}"))?;

    ui::attach_receiver(shutdown_tx, receiver);
    let exit_code = ui::run();
    watcher_stop.store(true, Ordering::Release);
    let _ = watcher.join();
    let _ = std::fs::remove_file(&trace_path);
    log::info!("exiting with code {exit_code}");
    if exit_code != 0 {
        return Err(format!("the UI loop exited with code {exit_code}"));
    }
    Ok(())
}

fn acquire_single_instance() -> Result<HANDLE, String> {
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\jotaroxyz-airplay-receiver")) }
        .map_err(|error| format!("cannot create single-instance mutex: {error}"))?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err(
            "AirPlay Receiver is already running. Look for it in the notification area."
                .to_string(),
        );
    }
    Ok(handle)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
