//! Unix-socket accept loop.
//!
//! Lifecycle:
//! 1. Resolve the socket path.
//! 2. Probe for a live daemon (a successful connect → another instance
//!    already owns the socket; we exit rather than fight).
//! 3. Otherwise unlink any stale socket file and `bind`.
//! 4. Accept connections in a loop, spawning a per-connection task
//!    that reads one request, dispatches, writes one response, and
//!    closes the stream.
//!
//! Per-request connections (rather than long-lived multiplexed ones)
//! keep the wire format simple and the failure model obvious: a hung
//! handler can never wedge a future request from the same client,
//! because the next request is a fresh connection.

use crate::handlers::{self, HandlerConfig};
use crate::registry::PinRegistry;
use anyhow::{Context, Result};
use sniripaste_core::{read_frame, write_frame, FrameError, IpcRequest, IpcResponse};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::net::{UnixListener, UnixStream};

/// Serve forever on `socket_path`. Returns only on a fatal error
/// (failure to bind, listener I/O error). Caller owns the registry
/// because the iced thread needs to share it.
pub async fn serve(
    socket_path: PathBuf,
    config: HandlerConfig,
    registry: Arc<PinRegistry>,
) -> Result<()> {
    let config = Arc::new(config);
    let listener = bind_socket(&socket_path).await?;
    tracing::info!(socket = %socket_path.display(), "daemon listening");

    loop {
        let (stream, _addr) = listener.accept().await.context("accept on daemon socket")?;
        let registry = Arc::clone(&registry);
        let config = Arc::clone(&config);
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, registry, config).await {
                tracing::warn!(error = %e, "connection handler error");
            }
        });
    }
}

/// Probe for a live daemon, then bind. If something is already
/// listening, refuse to start; if the file is stale (no listener),
/// unlink and retry.
async fn bind_socket(path: &Path) -> Result<UnixListener> {
    if path.exists() {
        match UnixStream::connect(path).await {
            Ok(_) => {
                anyhow::bail!(
                    "another sniripaste-daemon is already listening on {}",
                    path.display()
                );
            }
            Err(e) if is_socket_dead(&e) => {
                tracing::warn!(
                    socket = %path.display(),
                    "removing stale socket file",
                );
                std::fs::remove_file(path)
                    .with_context(|| format!("remove stale socket {}", path.display()))?;
            }
            Err(e) => {
                return Err(e).with_context(|| format!("probe existing socket {}", path.display()));
            }
        }
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create socket parent dir {}", parent.display()))?;
    }
    let listener =
        UnixListener::bind(path).with_context(|| format!("bind socket {}", path.display()))?;
    Ok(listener)
}

fn is_socket_dead(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
    )
}

async fn handle_connection(
    mut stream: UnixStream,
    registry: Arc<PinRegistry>,
    config: Arc<HandlerConfig>,
) -> Result<(), FrameError> {
    let request: IpcRequest = read_frame(&mut stream).await?;
    tracing::debug!(?request, "request");
    let response: IpcResponse = handlers::dispatch(&registry, &config, request).await;
    write_frame(&mut stream, &response).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// Binds, runs the accept loop in a background task, sends a
    /// `List` request, and verifies the empty-pins response.
    #[tokio::test]
    async fn list_round_trips_against_real_listener() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sniripaste.sock");
        let path_clone = path.clone();
        let server = tokio::spawn(async move {
            // serve() loops forever; the test will abort it.
            let _ = serve(
                path_clone,
                HandlerConfig::default(),
                Arc::new(PinRegistry::new()),
            )
            .await;
        });

        // Wait for the socket to appear (bind is sync after `serve`
        // starts, but the spawn may not have run yet).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if UnixStream::connect(&path).await.is_ok() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                panic!("daemon did not bind {} in time", path.display());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }

        let mut s = UnixStream::connect(&path).await.expect("connect");
        write_frame(&mut s, &IpcRequest::List).await.expect("write");
        let resp: IpcResponse = read_frame(&mut s).await.expect("read");
        assert!(matches!(resp, IpcResponse::Pins { pins } if pins.is_empty()));

        server.abort();
    }

    #[tokio::test]
    async fn close_unknown_id_round_trips_ok() {
        // Sanity: even paths that do real work go through the same
        // accept loop without wedging it on first invocation.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sniripaste.sock");
        let path_clone = path.clone();
        let server = tokio::spawn(async move {
            let _ = serve(
                path_clone,
                HandlerConfig::default(),
                Arc::new(PinRegistry::new()),
            )
            .await;
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if UnixStream::connect(&path).await.is_ok() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                panic!("daemon did not bind in time");
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }

        let mut s = UnixStream::connect(&path).await.expect("connect");
        write_frame(
            &mut s,
            &IpcRequest::Close {
                id: sniripaste_core::PinId::new(424242),
            },
        )
        .await
        .expect("write");
        let resp: IpcResponse = read_frame(&mut s).await.expect("read");
        assert!(matches!(resp, IpcResponse::Ok));

        server.abort();
    }

    #[tokio::test]
    async fn stale_socket_file_is_replaced() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sniripaste.sock");
        // Create a stale file: bind, then drop the listener (Tokio's
        // `UnixListener` does not unlink on drop, so the file persists).
        {
            let _stale = UnixListener::bind(&path).expect("bind stale");
        }
        assert!(path.exists());

        let path_clone = path.clone();
        let server = tokio::spawn(async move {
            let _ = serve(
                path_clone,
                HandlerConfig::default(),
                Arc::new(PinRegistry::new()),
            )
            .await;
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if UnixStream::connect(&path).await.is_ok() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                panic!("daemon did not replace stale socket");
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        server.abort();
    }
}
