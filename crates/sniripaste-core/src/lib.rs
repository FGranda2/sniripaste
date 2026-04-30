//! Shared types and wire framing for the sniripaste daemon ↔ CLI protocol.
//!
//! The wire format is **length-prefixed JSON**: a 4-byte big-endian `u32`
//! length, followed by exactly that many bytes of UTF-8 JSON. Frames are
//! capped to [`MAX_FRAME_BYTES`] to bound memory on a malformed peer.

#![deny(missing_docs)]

pub mod framing;
mod ipc;
mod pin_id;

pub use framing::{read_frame, write_frame, FrameError, MAX_FRAME_BYTES};
pub use ipc::{IpcError, IpcRequest, IpcResponse, PinSummary, PROTOCOL_VERSION};
pub use pin_id::PinId;

/// Default Unix-socket path, resolved from `$XDG_RUNTIME_DIR`.
///
/// Returns `None` if `XDG_RUNTIME_DIR` is unset or empty — callers must
/// surface this as a configuration error, never fall back to `/tmp`
/// (which is world-writable and unsuitable for a control socket).
#[must_use]
pub fn default_socket_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    if dir.is_empty() {
        return None;
    }
    let mut p = std::path::PathBuf::from(dir);
    p.push("sniripaste.sock");
    Some(p)
}
