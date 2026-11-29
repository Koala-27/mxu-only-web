pub mod commands;
mod mxu_actions;
pub mod screenshot_service;
mod web_server;
pub mod ws_broadcast;

use commands::{AppConfigState, MaaState};
use std::{net::Ipv4Addr, sync::Arc};
use tokio::net::TcpListener;
use ws_broadcast::WsBroadcast;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let project_dir = commands::utils::get_exe_directory()?;
    let config = Arc::new(AppConfigState::default());
    config.load_interface(&project_dir);
    config.load_config(&commands::utils::get_app_data_dir()?);

    let maa = Arc::new(MaaState::default());
    let library_dir = commands::get_maafw_dir()?;
    let library = library_dir.join("libMaaFramework.so");
    if library.is_file() {
        match maa_framework::load_library(&library) {
            Ok(()) => {
                maa_framework::configure_logging(&project_dir.join("debug").to_string_lossy())?;
                *maa.lib_dir.lock().unwrap() = Some(library_dir);
            }
            Err(error) => eprintln!("MaaFramework load failed: {error}"),
        }
    }

    let port = config
        .config
        .lock()
        .unwrap()
        .pointer("/settings/webServerPort")
        .and_then(serde_json::Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port > 0)
        .unwrap_or(web_server::DEFAULT_PORT);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let address = listener.local_addr()?;
    let events = Arc::new(WsBroadcast::new(256));
    let app = web_server::router(config, maa.clone(), events, address.port());
    eprintln!("MXU Web listening on http://{address}");

    let result = tokio::select! {
        result = async { axum::serve(listener, app).await } => result,
        result = shutdown_signal() => result,
    };
    commands::focus::cancel_all();
    maa.cleanup_all_agent_children();
    result?;
    Ok(())
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await
    }
}
