mod api;
mod auth;
mod thumbs;

use anyhow::{Context, Result, bail};
use nr_catalog::Catalog;
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub struct AppState {
    pub cat: Mutex<Catalog>,
    pub token: String,
    pub port: u16,
}

struct Args {
    catalog: PathBuf,
    ui: Option<PathBuf>,
    port: u16,
    token: Option<String>,
}

fn parse_args() -> Result<Args> {
    let mut it = std::env::args().skip(1);
    let mut args = Args {
        catalog: PathBuf::new(),
        ui: None,
        port: 0,
        token: std::env::var("NR_TOKEN").ok(),
    };
    while let Some(a) = it.next() {
        let mut val = || it.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--catalog" => args.catalog = val()?.into(),
            "--ui" => args.ui = Some(val()?.into()),
            "--port" => args.port = val()?.parse().context("--port")?,
            _ => bail!(
                "unknown argument {a}\nusage: nr-core --catalog <dir> [--ui <dir>] [--port <n>]"
            ),
        }
    }
    if args.catalog.as_os_str().is_empty() {
        bail!("--catalog <dir> is required");
    }
    Ok(args)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let args = parse_args()?;
    let cat = tokio::task::spawn_blocking({
        let dir = args.catalog.clone();
        move || Catalog::open(&dir)
    })
    .await??;
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], args.port))).await?;
    let port = listener.local_addr()?.port();
    let token = args.token.unwrap_or_else(auth::random_token);
    tracing::info!(photos = cat.index.ids.len(), port, "catalog open");
    let state = Arc::new(AppState {
        cat: Mutex::new(cat),
        token,
        port,
    });
    let app = api::router(state.clone(), args.ui);
    // The Electron shell waits for this exact line on stdout.
    println!("NR_CORE_READY {}", serde_json::json!({ "port": port }));
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}
