//! GPU-side thumbnail cache for grid cards and the preview overlay.
//!
//! Decoding happens off-thread in `arca_engine::thumbs::ThumbService`; this
//! store drains finished decodes once per frame, premultiplies the pixels
//! (optics-gfx blends SRC_OVER) and uploads them as `optics_gfx_image`s. Only
//! cards that are actually built (the virtualized visible window) ever request
//! a thumbnail, so scrolling a large folder decodes lazily.

mod picture;
pub(crate) use picture::Picture;

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use arca_engine::thumbs::{Thumb, ThumbService};
use optics_ui::gfx::sys as gfx_sys;

use optics_ui::gfx::Device;

/// An uploaded GPU thumbnail texture together with its pixel dimensions,
/// cached at upload time so frame rendering never needs per-frame FFI queries
/// for width and height.
pub(crate) struct UploadedThumb {
    pub(crate) raw: *mut gfx_sys::optics_gfx_image,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Drop for UploadedThumb {
    fn drop(&mut self) {
        // SAFETY: each successful creation transfers one reference to this
        // owner. The window stop hook clears both caches before teardown.
        unsafe { gfx_sys::optics_gfx_image_release(self.raw) };
    }
}

/// Mirrors the service-side cache cap: beyond this, oldest uploads are
/// released. `get`-based re-upload below covers any eviction-order skew
/// between the two stores.
const MAX_UPLOADS: usize = 512;

/// GPU upload time allowed per frame. Each upload is ~1 ms; entering a
/// cached folder can finish dozens of disk-cache hits at once, and uploading
/// them all in one frame produced 50-80 ms frames. The rest wait for the
/// next frame (newest first, as those are the rows just scrolled into view).
const UPLOAD_BUDGET: Duration = Duration::from_millis(4);

/// Extensions the core decoder can produce pixels for (embedded covers or
/// the image file itself).
pub(crate) fn is_thumbable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    ext != lower && matches!(ext, "flac" | "mp3" | "png" | "jpg" | "jpeg")
}

pub(crate) struct ThumbStore {
    pub(crate) device: Option<Device>,
    service: ThumbService,
    pub(crate) picture: Picture,
    images: HashMap<String, UploadedThumb>,
    order: VecDeque<String>,
    cwd: String,
    /// Applies to the listing only. Space always requests the full picture.
    enabled: bool,
    /// Decoded thumbs waiting for an upload slot, oldest first.
    backlog: VecDeque<(String, Thumb)>,
    /// Start of this frame's upload budget (set by `drain_uploads`).
    budget_start: Instant,
}

impl ThumbStore {
    /// Production store backed by the FreeDesktop thumbnail cache.
    pub fn new() -> ThumbStore {
        Self::from_service(ThumbService::new())
    }

    /// Store backed by an explicit cache directory.
    ///
    /// Embedders and tests pass a scratch path: `ThumbService::new` starts a
    /// janitor that prunes the user's real `~/.cache/thumbnails`, which a test
    /// process must never do.
    pub fn with_cache_dir(cache_dir: std::path::PathBuf) -> ThumbStore {
        Self::from_service(ThumbService::with_cache_dir(cache_dir))
    }

    fn from_service(service: ThumbService) -> ThumbStore {
        ThumbStore {
            device: None,
            service,
            picture: Picture::default(),
            images: HashMap::new(),
            order: VecDeque::new(),
            cwd: String::new(),
            enabled: true,
            backlog: VecDeque::new(),
            budget_start: Instant::now(),
        }
    }

    /// See [`ThumbService::set_wake_fn`].
    pub fn set_wake_fn(&mut self, wake: Option<arca_engine::watch::WakeFn>) {
        self.service.set_wake_fn(wake);
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Directory changes drop queued decodes (the visible window moved);
    /// decoded caches survive — re-entering a folder is instant.
    pub fn sync_cwd(&mut self, cwd: &str) {
        if self.cwd != cwd {
            self.cwd.clear();
            self.cwd.push_str(cwd);
            self.service.clear_pending();
        }
    }

    /// Move finished decodes onto the GPU within this frame's
    /// [`UPLOAD_BUDGET`], newest first; the rest stay queued and another
    /// frame is requested. Called once per frame, before the build. Without a
    /// device (headless) nothing was ever requested, so this is a no-op.
    pub fn drain_uploads(&mut self) {
        let Some(dev) = self.device.as_ref() else {
            return;
        };
        self.budget_start = Instant::now();
        self.backlog.extend(self.service.drain());
        if self.backlog.is_empty() {
            return;
        }
        // Record every thumbnail uploaded in this frame's budget into a single
        // batched command buffer / queue submit.
        let _batch = dev.uploads_begin().ok();
        while self.budget_start.elapsed() < UPLOAD_BUDGET {
            let Some((path, thumb)) = self.backlog.pop_back() else {
                break;
            };
            if let Some(image) = upload(dev, &thumb) {
                Self::insert(&mut self.images, &mut self.order, path, image);
            }
        }
        drop(_batch);
        if !self.backlog.is_empty() {
            arca_engine::telemetry::counter("ui.thumb_upload_deferred", self.backlog.len() as u64);
            optics_app::Application::request_frame();
        }
    }

    /// A drag ghost mirrors the source card without scheduling extra work.
    pub fn cached(&self, path: &str) -> Option<&UploadedThumb> {
        self.images.get(path).filter(|_| self.enabled)
    }

    /// The uploaded image for `path`, requesting a decode on miss. Returns
    /// None headless, while decoding, for files without artwork, or when
    /// thumbnails are disabled.
    pub fn image_for(&mut self, path: &str) -> Option<&UploadedThumb> {
        if !self.enabled {
            return None;
        }
        let dev = self.device.as_ref()?;
        if !self.images.contains_key(path) {
            let Some(thumb) = self.service.get(path) else {
                self.service.request(path);
                return None;
            };
            if self.budget_start.elapsed() >= UPLOAD_BUDGET {
                optics_app::Application::request_frame();
                return None;
            }
            let image = upload(dev, thumb)?;
            Self::insert(&mut self.images, &mut self.order, path.to_owned(), image);
        }
        self.images.get(path)
    }

    fn insert(
        images: &mut HashMap<String, UploadedThumb>,
        order: &mut VecDeque<String>,
        path: String,
        image: UploadedThumb,
    ) {
        if images.insert(path.clone(), image).is_some() {
            order.retain(|p| p != &path);
        }
        order.push_back(path);
        while order.len() > MAX_UPLOADS {
            if let Some(oldest) = order.pop_front() {
                images.remove(&oldest);
            }
        }
    }

    pub fn release_all(&mut self) {
        self.picture.clear();
        self.picture.device = None;
        self.images.clear();
        self.order.clear();
        self.device = None;
    }
}

/// Upload one decode using the optics-gfx premultiplied region upload.
///
/// The image is created `APPEND_ONLY` and written exactly once, which is the
/// contract Optics ADR-0193 defines for monotonic uploads: previously unused,
/// disjoint texels only. Snapshots therefore share the live backing image with
/// no whole-image copy-on-write, and the cache never rewrites a pinned texture
/// (an evicted thumbnail is released and re-decoded, never updated in place).
fn upload(device: &Device, thumb: &Thumb) -> Option<UploadedThumb> {
    let _span = arca_engine::telemetry::span("ui.thumb_upload");
    let desc = gfx_sys::optics_gfx_image_desc {
        type_: gfx_sys::optics_gfx_struct_type::OPTICS_GFX_TYPE_IMAGE_DESC,
        next: std::ptr::null(),
        width: thumb.width,
        height: thumb.height,
        format: gfx_sys::optics_gfx_format::OPTICS_GFX_FORMAT_RGBA8_UNORM,
        initial_data: std::ptr::null(),
        usage: gfx_sys::optics_gfx_image_usage::OPTICS_GFX_IMAGE_USAGE_APPEND_ONLY,
    };
    let mut out = std::ptr::null_mut();
    // SAFETY: device is the live optics-window device.
    let rc = unsafe { gfx_sys::optics_gfx_image_create(device.as_raw(), &desc, &mut out) };
    if rc != gfx_sys::optics_gfx_result::OPTICS_GFX_OK || out.is_null() {
        return None;
    }
    let image = UploadedThumb {
        raw: out,
        width: thumb.width,
        height: thumb.height,
    };
    let update = gfx_sys::optics_gfx_image_update_region_opts {
        x: 0,
        y: 0,
        width: thumb.width,
        height: thumb.height,
        data: thumb.rgba.as_ptr().cast(),
        row_bytes: 0,
        bytes: thumb.rgba.len(),
        premultiply: true,
    };
    // SAFETY: out is valid and newly allocated; thumb.rgba holds straight RGBA8 pixels.
    let rc = unsafe { gfx_sys::optics_gfx_image_update_region(out, &update) };
    (rc == gfx_sys::optics_gfx_result::OPTICS_GFX_OK).then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keep the listing dispatch in sync with the desktop thumbnail cache.
    #[test]
    fn thumbable_matches_the_decoder_feature_set() {
        for name in [
            "cover.flac",
            "track.mp3",
            "photo.png",
            "photo.jpg",
            "photo.jpeg",
            // Case-insensitive, like the decoder's extension check.
            "PHOTO.PNG",
            "Cover.FLAC",
        ] {
            assert!(is_thumbable(name), "{name} must be decodable");
        }

        for name in [
            // Additional formats are only decoded on explicit preview.
            "photo.gif",
            "photo.webp",
            "photo.bmp",
            "photo.tiff",
            "document.pdf",
            "notes.txt",
            // No extension at all (also guards the empty-extension case).
            "README",
            "archive.tar.gz",
            // A leading dot is not an extension.
            ".hidden",
        ] {
            assert!(!is_thumbable(name), "{name} must not be requested");
        }
    }

    /// A directory change drops queued work but keeps decoded pixels, so
    /// returning to a folder is instant.
    #[test]
    fn sync_cwd_drops_pending_work_only() {
        let dir = crate::test_support::ScratchDir::new("arca-thumb-store");
        let mut store = ThumbStore::with_cache_dir(dir.path().join("cache"));
        store.sync_cwd("/a");
        store.sync_cwd("/a");
        assert_eq!(store.cwd, "/a");

        store.sync_cwd("/b");
        assert_eq!(store.cwd, "/b");
    }

    /// Without a GPU device (headless tests), requesting a thumbnail must be
    /// a harmless no-op rather than a null-pointer upload.
    #[test]
    fn image_for_without_a_device_returns_none() {
        let dir = crate::test_support::ScratchDir::new("arca-thumb-none");
        let mut store = ThumbStore::with_cache_dir(dir.path().join("cache"));
        store.sync_cwd("/tmp");
        assert!(store.image_for("/tmp/anything.png").is_none());
    }
}
