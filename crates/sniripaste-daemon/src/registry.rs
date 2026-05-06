//! In-memory pin registry.
//!
//! Owns the authoritative set of live pins for the daemon process. IDs
//! are minted from a monotonically increasing `u64` and never reused —
//! this lets a CLI print an id, the user act on it later, and us be
//! certain we are addressing the same pin (or `Close` on an unknown id
//! returns the idempotent `Ok` that the contract promises).
//!
//! For MVP the registry stores only metadata; the `iced` window handle
//! and pixel buffers land later. Storage is `std::sync::Mutex` rather
//! than `tokio::sync::Mutex` because every operation is non-async and
//! the critical section is a few HashMap ops.

use image::RgbaImage;
use sniripaste_core::{PinId, PinSummary};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Metadata + pixels for a single live pin. The image is held under
/// `Arc` so the GUI thread (phase 5b) can clone a handle without
/// touching the mutex.
///
/// `width` / `height` are physical pixel dimensions of the captured
/// image. `logical_width` / `logical_height` are what the window
/// should be sized to in compositor logical units — this matches the
/// region the user dragged on a HiDPI output, so the pin renders at
/// the same on-screen size as the source. For clipboard pins (where
/// logical info isn't available) we fall back to physical dimensions.
#[derive(Debug, Clone)]
struct PinEntry {
    width: u32,
    height: u32,
    logical_width: u32,
    logical_height: u32,
    created_at_unix_ms: u64,
    image: Arc<RgbaImage>,
}

/// Process-wide pin registry. Cheap to clone the `Arc` wrapper; the
/// lock is fine-grained.
#[derive(Debug, Default)]
pub struct PinRegistry {
    next_id: AtomicU64,
    // INVARIANT: the lock is only held for the duration of a single
    // HashMap operation (insert/remove/snapshot). No `.await` ever
    // happens with this lock held — keeps `std::sync::Mutex` safe under
    // the multi-threaded runtime and rules out cross-task deadlocks.
    pins: Mutex<HashMap<PinId, PinEntry>>,
}

impl PinRegistry {
    /// Construct an empty registry. IDs start at 1 — `0` is reserved
    /// as a sentinel for "unset" if we ever need one.
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            pins: Mutex::new(HashMap::new()),
        }
    }

    /// Snapshot every live pin as a `PinSummary` vector, sorted by id
    /// for stable output. Order matters for tests and for users
    /// scrolling a long list.
    pub fn list(&self) -> Vec<PinSummary> {
        let guard = match self.pins.lock() {
            Ok(g) => g,
            // Mutex poisoning means a previous holder panicked. The
            // map state is still readable; we recover rather than
            // propagate a panic into the IPC loop.
            Err(poisoned) => {
                tracing::error!("pin registry mutex was poisoned; recovering");
                poisoned.into_inner()
            }
        };
        let mut out: Vec<PinSummary> = guard
            .iter()
            .map(|(id, entry)| PinSummary {
                id: *id,
                width: entry.width,
                height: entry.height,
                created_at_unix_ms: entry.created_at_unix_ms,
            })
            .collect();
        out.sort_by_key(|p| p.id);
        out
    }

    /// Remove a pin by id. Returns `true` if the pin existed; the
    /// daemon currently maps both outcomes to `IpcResponse::Ok` per
    /// the idempotent-close contract, but the bool is exposed so
    /// future audit logging can distinguish them.
    pub fn close(&self, id: PinId) -> bool {
        let mut guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&id).is_some()
    }

    /// Drop every pin and return how many were removed.
    pub fn close_all(&self) -> usize {
        let mut guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let n = guard.len();
        guard.clear();
        n
    }

    /// Insert a new pin (with its captured pixels) and return its
    /// freshly minted id.
    ///
    /// `logical_size` is the size the **window** should open at, in
    /// compositor logical units — usually the size of the region the
    /// user dragged on slurp. Pass `None` when no logical size is
    /// available (e.g. clipboard pins) and the image's pixel
    /// dimensions are used instead.
    pub fn insert(
        &self,
        image: Arc<RgbaImage>,
        logical_size: Option<(u32, u32)>,
        created_at_unix_ms: u64,
    ) -> PinId {
        let id = PinId::new(self.next_id.fetch_add(1, Ordering::Relaxed));
        let width = image.width();
        let height = image.height();
        let (logical_width, logical_height) = logical_size.unwrap_or((width, height));
        let mut guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(
            id,
            PinEntry {
                width,
                height,
                logical_width,
                logical_height,
                created_at_unix_ms,
                image,
            },
        );
        id
    }

    /// Borrow a pin's pixels by cloning the `Arc`. Returns `None` if
    /// the pin is not (or no longer) registered.
    #[allow(dead_code)] // used by the GUI thread
    pub fn image(&self, id: PinId) -> Option<Arc<RgbaImage>> {
        let guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&id).map(|e| Arc::clone(&e.image))
    }

    /// Replace a pin's image in place. Used by the keyboard-driven
    /// transforms (rotate / flip) so subsequent operations compose
    /// against the latest pixels rather than the original capture.
    ///
    /// `swap_logical` controls the logical-size book-keeping:
    /// - `true` for 90°/270° rotations — the window's expected aspect
    ///   ratio inverts, so width/height swap.
    /// - `false` for flips — pixel content changes but dimensions
    ///   don't.
    ///
    /// Returns `true` if the pin existed and was updated, `false`
    /// otherwise (caller can decide whether that is a warning or
    /// silent miss).
    #[allow(dead_code)] // used by the GUI thread
    pub fn replace_image(&self, id: PinId, image: Arc<RgbaImage>, swap_logical: bool) -> bool {
        let mut guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let entry = match guard.get_mut(&id) {
            Some(e) => e,
            None => return false,
        };
        entry.width = image.width();
        entry.height = image.height();
        if swap_logical {
            std::mem::swap(&mut entry.logical_width, &mut entry.logical_height);
        }
        entry.image = image;
        true
    }

    /// Logical (compositor-units) size the pin window should open at.
    /// Returns `None` if the pin is not registered.
    #[allow(dead_code)] // used by the GUI thread
    pub fn logical_size(&self, id: PinId) -> Option<(u32, u32)> {
        let guard = match self.pins.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&id).map(|e| (e.logical_width, e.logical_height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(width: u32, height: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([0, 0, 0, 255]),
        ))
    }

    #[test]
    fn new_registry_is_empty() {
        let r = PinRegistry::new();
        assert!(r.list().is_empty());
    }

    #[test]
    fn insert_then_list_then_close() {
        let r = PinRegistry::new();
        let id1 = r.insert(fixture(800, 600), None, 1_700_000_000_000);
        let id2 = r.insert(fixture(1920, 1080), None, 1_700_000_000_500);
        let listing = r.list();
        assert_eq!(listing.len(), 2);
        assert_eq!(listing[0].id, id1);
        assert_eq!(listing[0].width, 800);
        assert_eq!(listing[1].id, id2);
        assert_eq!(listing[1].width, 1920);
        assert!(r.close(id1));
        assert!(!r.close(id1), "second close on same id is a miss");
        assert_eq!(r.list().len(), 1);
    }

    #[test]
    fn close_all_clears_and_counts() {
        let r = PinRegistry::new();
        r.insert(fixture(1, 1), None, 0);
        r.insert(fixture(2, 2), None, 0);
        assert_eq!(r.close_all(), 2);
        assert!(r.list().is_empty());
        assert_eq!(r.close_all(), 0);
    }

    #[test]
    fn ids_are_not_reused() {
        let r = PinRegistry::new();
        let id1 = r.insert(fixture(1, 1), None, 0);
        r.close(id1);
        let id2 = r.insert(fixture(1, 1), None, 0);
        assert_ne!(id1, id2);
    }

    #[test]
    fn image_returns_pixels_by_id() {
        let r = PinRegistry::new();
        let id = r.insert(fixture(4, 3), None, 0);
        let img = r.image(id).expect("image present");
        assert_eq!(img.width(), 4);
        assert_eq!(img.height(), 3);
        r.close(id);
        assert!(r.image(id).is_none());
    }

    #[test]
    fn logical_size_falls_back_to_image_dimensions() {
        let r = PinRegistry::new();
        let id = r.insert(fixture(1393, 220), None, 0);
        assert_eq!(r.logical_size(id), Some((1393, 220)));
    }

    #[test]
    fn replace_image_swaps_logical_when_requested() {
        let r = PinRegistry::new();
        let id = r.insert(fixture(800, 600), Some((400, 300)), 0);
        let rotated = Arc::new(RgbaImage::from_pixel(600, 800, image::Rgba([0, 0, 0, 255])));
        assert!(r.replace_image(id, rotated, true));
        assert_eq!(r.logical_size(id), Some((300, 400)));
        let img = r.image(id).expect("image present");
        assert_eq!(img.width(), 600);
        assert_eq!(img.height(), 800);
    }

    #[test]
    fn replace_image_keeps_logical_when_not_requested() {
        let r = PinRegistry::new();
        let id = r.insert(fixture(800, 600), Some((400, 300)), 0);
        let flipped = Arc::new(RgbaImage::from_pixel(800, 600, image::Rgba([0, 0, 0, 255])));
        assert!(r.replace_image(id, flipped, false));
        assert_eq!(r.logical_size(id), Some((400, 300)));
    }

    #[test]
    fn replace_image_unknown_id_is_miss() {
        let r = PinRegistry::new();
        let new_img = Arc::new(RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 255])));
        assert!(!r.replace_image(PinId::new(99), new_img, false));
    }

    #[test]
    fn logical_size_records_explicit_value() {
        // Mimics the HiDPI capture case: physical 1393x220, logical 929x147.
        let r = PinRegistry::new();
        let id = r.insert(fixture(1393, 220), Some((929, 147)), 0);
        assert_eq!(r.logical_size(id), Some((929, 147)));
        // Image is still physical.
        let img = r.image(id).expect("image present");
        assert_eq!(img.width(), 1393);
        assert_eq!(img.height(), 220);
    }
}
