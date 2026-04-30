use crate::pin_id::PinId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Wire-protocol version. Bump on any breaking schema change.
///
/// Daemons reject requests whose `protocol` field does not match.
pub const PROTOCOL_VERSION: u16 = 1;

/// A single request from the CLI to the daemon. One request, one response,
/// then the connection closes — no streaming, no multiplexing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IpcRequest {
    /// Run an interactive region capture (`slurp`-driven), then pin the
    /// resulting image. Daemon-side, this is asynchronous; the response
    /// is returned only once the pin window is up (or capture is
    /// canceled / fails).
    Capture,

    /// Pin the current clipboard image, if any.
    Clipboard,

    /// Enumerate all live pins.
    List,

    /// Close the named pin. Idempotent: closing an unknown id is `Ok`,
    /// not an error, so scripts can `close` without racing `list`.
    Close {
        /// The pin to close.
        id: PinId,
    },

    /// Close every live pin.
    CloseAll,
}

/// Successful reply payload, or a structured error.
///
/// `Error` is in-band rather than out-of-band because Unix-socket EOFs
/// are ambiguous: a peer that crashed mid-write looks identical to a
/// peer that completed cleanly. An explicit `Error` variant disambiguates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum IpcResponse {
    /// Generic success with no payload (`Close`, `CloseAll`).
    Ok,

    /// Reply to `List`.
    Pins {
        /// Live pins. May be empty.
        pins: Vec<PinSummary>,
    },

    /// Reply to `Capture` / `Clipboard`: the pin that was created.
    Pinned {
        /// Identifier of the newly created pin.
        id: PinId,
    },

    /// Structured failure. See [`IpcError`].
    Error(IpcError),
}

/// Lightweight description of a pin returned by `List`.
///
/// Intentionally minimal — clients render a table; richer queries can be
/// added without breaking the wire format because this is a struct, not
/// a tuple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinSummary {
    /// Pin identifier.
    pub id: PinId,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Wall-clock creation time, milliseconds since the Unix epoch.
    pub created_at_unix_ms: u64,
}

/// Daemon-side failures, serialized in [`IpcResponse::Error`].
///
/// Each variant carries enough context for the CLI to render a useful
/// message without inspecting the daemon's logs.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IpcError {
    /// Functionality is recognized but not yet implemented in this build.
    /// Used during MVP scaffolding so the IPC loop is exercisable before
    /// capture/window code lands.
    #[error("not implemented: {feature}")]
    NotImplemented {
        /// Short label for the missing feature, e.g. `"capture"`.
        feature: String,
    },

    /// Region selection (`slurp`) was canceled by the user.
    #[error("capture canceled")]
    CaptureCanceled,

    /// Screen capture failed.
    #[error("capture failed: {message}")]
    CaptureFailed {
        /// Operator-facing detail.
        message: String,
    },

    /// Clipboard contained no image, or no clipboard provider was found.
    #[error("clipboard does not contain an image")]
    ClipboardNoImage,

    /// Request was malformed or schema-incompatible.
    #[error("bad request: {message}")]
    BadRequest {
        /// Operator-facing detail.
        message: String,
    },

    /// Wire protocol versions don't match.
    #[error("protocol mismatch: client={client}, daemon={daemon}")]
    ProtocolMismatch {
        /// Version reported by the client.
        client: u16,
        /// Version compiled into the daemon.
        daemon: u16,
    },

    /// Catch-all for unexpected daemon-internal failure. The string is
    /// for humans; do not pattern-match on it.
    #[error("internal daemon error: {message}")]
    Internal {
        /// Operator-facing detail.
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip<T>(value: &T)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_string(value).expect("serialize");
        let back: T = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(value, &back, "json was: {json}");
    }

    #[test]
    fn requests_roundtrip() {
        roundtrip(&IpcRequest::Capture);
        roundtrip(&IpcRequest::Clipboard);
        roundtrip(&IpcRequest::List);
        roundtrip(&IpcRequest::Close { id: PinId::new(42) });
        roundtrip(&IpcRequest::CloseAll);
    }

    #[test]
    fn responses_roundtrip() {
        roundtrip(&IpcResponse::Ok);
        roundtrip(&IpcResponse::Pinned { id: PinId::new(7) });
        roundtrip(&IpcResponse::Pins {
            pins: vec![PinSummary {
                id: PinId::new(1),
                width: 1920,
                height: 1080,
                created_at_unix_ms: 1_700_000_000_000,
            }],
        });
        roundtrip(&IpcResponse::Error(IpcError::CaptureCanceled));
        roundtrip(&IpcResponse::Error(IpcError::ProtocolMismatch {
            client: 1,
            daemon: 2,
        }));
    }

    #[test]
    fn pin_id_serializes_transparently() {
        let id = PinId::new(99);
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, "99");
    }
}
