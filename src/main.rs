use std::io::IsTerminal;

use hometrainer::{AppState, Config};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("hometrainer=info,tower_http=info")),
        )
        // Plain text in `docker compose logs`, colours in a terminal.
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            tracing::error!("invalid configuration: {err}");
            std::process::exit(2);
        }
    };
    tracing::info!(
        bind = %config.bind,
        database_url = %config.database_url,
        base_url = %config.base_url,
        "starting hometrainer {}",
        env!("CARGO_PKG_VERSION"),
    );

    let db = match hometrainer::db::connect(&config.database_url).await {
        Ok(db) => db,
        Err(err) => {
            tracing::error!("cannot open database {}: {err}", config.database_url);
            std::process::exit(1);
        }
    };
    tracing::info!("database ready");

    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let state = AppState::new(db.clone(), config);
    axum::serve(listener, hometrainer::app(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    db.close().await;
    tracing::info!("stopped");
    Ok(())
}

/// Resolves on Ctrl-C or SIGTERM (`docker stop`), so in-flight requests can finish.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
