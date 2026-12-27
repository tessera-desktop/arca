//! Lightweight Quick Look data extraction.
//!
//! The UI owns presentation and animation; this module performs bounded file
//! reads and turns a path into safe metadata/text that can be rendered without
//! blocking on an external preview service.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::format::{format_size, format_time};

const READ_LIMIT: u64 = 96 * 1024;
const TEXT_LIMIT: usize = 20 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Directory,
    Text,
    Image,
    Audio,
    Video,
    Archive,
    Generic,
    /// Device node, FIFO, or socket: never read, only described.
    Special,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub title: String,
    pub path: String,
    pub kind: PreviewKind,
    pub subtitle: String,
    pub facts: Vec<(String, String)>,
    /// Original pixel dimensions after EXIF orientation, when available
    /// from the bounded file prefix without decoding the image.
    pub image_size: Option<(u32, u32)>,
    /// Bounded UTF-8 text excerpt for text-like files.
    pub text: Option<String>,
}

impl Preview {
    pub fn load(path: &str) -> Preview {
        let _span = crate::telemetry::span("preview.load");
        let source = Path::new(path);
        let title = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| path.to_string());
        let Ok(metadata) = std::fs::symlink_metadata(source) else {
            return Preview {
                title,
                path: path.into(),
                kind: PreviewKind::Generic,
                subtitle: "Preview unavailable".into(),
                facts: Vec::new(),
                image_size: None,
                text: None,
            };
        };

        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| format_time(duration.as_secs() as i64))
            .unwrap_or_else(|| "Unknown".into());

        if metadata.is_dir() {
            let count = std::fs::read_dir(source)
                .map(|items| items.take(10_001).filter_map(Result::ok).count())
                .unwrap_or(0);
            let count_label = if count > 10_000 {
                "More than 10,000 items".into()
            } else {
                format!("{count} item{}", if count == 1 { "" } else { "s" })
            };
            return Preview {
                title,
                path: path.into(),
                kind: PreviewKind::Directory,
                subtitle: count_label.clone(),
                facts: vec![
                    ("Contents".into(), count_label),
                    ("Modified".into(), modified),
                ],
                image_size: None,
                text: None,
            };
        }

        // Character devices, block devices, FIFOs, and sockets are not
        // documents: reading them may block forever (an unconnected FIFO
        // never returns from `open`) and their contents are not file text.
        // Report the node type instead of guessing a MIME kind for them.
        if !metadata.is_file() {
            let node = node_kind_label(&metadata);
            return Preview {
                title,
                path: path.into(),
                kind: PreviewKind::Special,
                subtitle: node.clone(),
                facts: vec![("Type".into(), node), ("Modified".into(), modified)],
                image_size: None,
                text: None,
            };
        }

        let mime = crate::mime::guess_mime_type(source);
        let kind = kind_for_mime(&mime);
        let mut facts = vec![
            ("Size".into(), format_size(metadata.len())),
            ("Modified".into(), modified),
            ("Type".into(), mime.clone()),
        ];

        let bytes = read_prefix(source);
        let image_size = if kind == PreviewKind::Image {
            crate::thumbs::preview_dimensions(&bytes)
        } else {
            None
        };
        if let Some((width, height)) = image_size {
            facts.insert(1, ("Dimensions".into(), format!("{width} × {height}")));
        }

        let text = if kind == PreviewKind::Text
            || (kind == PreviewKind::Generic && looks_like_text(&bytes))
        {
            Some(text_excerpt(&bytes))
        } else {
            None
        };
        let subtitle = match kind {
            PreviewKind::Text => "Text document",
            PreviewKind::Image => "Image",
            PreviewKind::Audio => "Audio",
            PreviewKind::Video => "Video",
            PreviewKind::Archive => "Archive",
            PreviewKind::Special => "Special file",
            _ if text.is_some() => "Text document",
            _ => "File",
        }
        .into();

        Preview {
            title,
            path: path.into(),
            kind,
            subtitle,
            facts,
            image_size,
            text,
        }
    }
}

fn kind_for_mime(mime: &str) -> PreviewKind {
    if mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/toml"
        || mime == "application/yaml"
        || mime == "application/xml"
        || mime == "application/javascript"
    {
        PreviewKind::Text
    } else if mime.starts_with("image/") {
        PreviewKind::Image
    } else if mime.starts_with("audio/") {
        PreviewKind::Audio
    } else if mime.starts_with("video/") {
        PreviewKind::Video
    } else if mime == "application/zip"
        || mime == "application/x-tar"
        || mime == "application/gzip"
        || mime == "application/x-xz"
        || mime == "application/x-7z-compressed"
    {
        PreviewKind::Archive
    } else {
        PreviewKind::Generic
    }
}

/// Human label for a non-regular filesystem node (device, FIFO, socket).
fn node_kind_label(metadata: &std::fs::Metadata) -> String {
    use std::os::unix::fs::FileTypeExt;
    let file_type = metadata.file_type();
    if file_type.is_fifo() {
        "Named pipe"
    } else if file_type.is_socket() {
        "Socket"
    } else if file_type.is_char_device() {
        "Character device"
    } else if file_type.is_block_device() {
        "Block device"
    } else {
        "Special file"
    }
    .to_string()
}

/// Read at most [`READ_LIMIT`] bytes from `path`.
///
/// Regular files only: opening a FIFO, character device, or socket for
/// reading can block indefinitely (a FIFO with no writer never returns from
/// `open`), which would freeze the UI thread inside the Space-bar preview.
/// Unreadable or special files simply yield no text/prefix bytes.
fn read_prefix(path: &Path) -> Vec<u8> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        _ => return Vec::new(),
    }
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let _ = file.take(READ_LIMIT).read_to_end(&mut bytes);
    bytes
}

fn looks_like_text(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let sample = &bytes[..bytes.len().min(4096)];
    !sample.contains(&0)
        && sample
            .iter()
            .filter(|&&byte| byte < 0x09 || (byte > 0x0d && byte < 0x20))
            .count()
            * 20
            < sample.len()
}

fn text_excerpt(bytes: &[u8]) -> String {
    let end = bytes.len().min(TEXT_LIMIT);
    let mut text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    text = text
        .chars()
        .map(|ch| {
            if ch == '\t' || ch == '\n' || !ch.is_control() {
                ch
            } else {
                '�'
            }
        })
        .collect();
    if bytes.len() > end {
        text.push_str("\n\n… Preview truncated");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat};
    use test_support::fs::TestDir;

    #[test]
    fn reports_original_dimensions_for_each_supported_format() {
        let dir = TestDir::new("preview-formats");
        let image = DynamicImage::new_rgba8(48, 32);
        for format in [
            ImageFormat::Png,
            ImageFormat::Gif,
            ImageFormat::Bmp,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Ico,
        ] {
            let path = dir.join(format!("picture.{}", format.extensions_str()[0]));
            image.save_with_format(&path, format).unwrap();
            let preview = Preview::load(path.to_str().unwrap());
            assert_eq!(preview.image_size, Some((48, 32)), "{format:?}");
            assert!(preview.text.is_none());
        }
    }

    fn encode_oriented(mut encoder: impl ImageEncoder, orientation: u8) {
        // Little-endian TIFF with one SHORT entry for EXIF Orientation.
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend_from_slice(&[orientation, 0, 0, 0, 0, 0, 0, 0]);
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .write_image(&[0; 12 * 8 * 3], 12, 8, ExtendedColorType::Rgb8)
            .unwrap();
    }

    #[test]
    fn dimensions_match_rendered_orientation_including_mirrored_quarter_turns() {
        let dir = TestDir::new("preview-exif");
        for orientation in 1..=8 {
            let mut bytes = Vec::new();
            encode_oriented(
                image::codecs::jpeg::JpegEncoder::new(&mut bytes),
                orientation,
            );
            let path = dir.write("rotated.jpg", &bytes);
            let preview = Preview::load(path.to_str().unwrap());
            let rendered = crate::thumbs::decode_preview(&path).unwrap();
            let (w, h) = if orientation >= 5 { (8, 12) } else { (12, 8) };
            assert_eq!(preview.image_size, Some((w, h)));
            assert_eq!((rendered.width, rendered.height), (w, h));
            assert!(
                preview
                    .facts
                    .contains(&("Dimensions".into(), format!("{w} × {h}")))
            );
        }
    }

    #[test]
    fn sizing_stops_at_the_prefix_even_when_the_worker_can_decode_the_file() {
        let dir = TestDir::new("preview-prefix");
        let mut jpeg = Vec::new();
        encode_oriented(image::codecs::jpeg::JpegEncoder::new(&mut jpeg), 6);
        let mut bytes = jpeg[..2].to_vec();
        // Two long JPEG comments push the image header past READ_LIMIT.
        for _ in 0..2 {
            bytes.extend_from_slice(&[0xff, 0xfe, 0xc0, 0x02]);
            bytes.resize(bytes.len() + 0xc000, b' ');
        }
        bytes.extend_from_slice(&jpeg[2..]);
        let path = dir.write("long-header.jpg", bytes);
        let preview = Preview::load(path.to_str().unwrap());
        assert_eq!(preview.image_size, None);
        let rendered = crate::thumbs::decode_preview(&path).unwrap();
        assert_eq!((rendered.width, rendered.height), (8, 12));
    }

    #[test]
    fn webp_exif_must_fit_the_available_bytes() {
        let mut bytes = Vec::new();
        encode_oriented(
            image::codecs::webp::WebPEncoder::new_lossless(&mut bytes),
            6,
        );
        assert_eq!(crate::thumbs::preview_dimensions(&bytes), Some((8, 12)));
        let exif = bytes.windows(4).position(|tag| tag == b"EXIF").unwrap();
        bytes[exif + 4..exif + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(crate::thumbs::preview_dimensions(&bytes), Some((12, 8)));
    }

    #[test]
    fn header_sizing_does_not_require_pixels_or_exceed_decode_limits() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(48, 32)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        let start = bytes.windows(4).position(|tag| tag == b"IDAT").unwrap() + 4;
        assert_eq!(
            crate::thumbs::preview_dimensions(&bytes[..start]),
            Some((48, 32))
        );
        assert_eq!(crate::thumbs::preview_dimensions(&bytes[..8]), None);

        let mut gif = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgba8(48, 32)
            .write_to(&mut gif, ImageFormat::Gif)
            .unwrap();
        let mut gif = gif.into_inner();
        for (width, height) in [(0u16, 1u16), (32769, 1), (16384, 16384)] {
            gif[6..8].copy_from_slice(&width.to_le_bytes());
            gif[8..10].copy_from_slice(&height.to_le_bytes());
            assert_eq!(crate::thumbs::preview_dimensions(&gif), None);
        }
    }

    #[test]
    fn text_detection_rejects_binary_data() {
        assert!(looks_like_text(b"hello\nworld"));
        assert!(!looks_like_text(b"abc\0def"));
    }

    /// A FIFO named like a document must not block the UI thread: opening it
    /// for reading waits for a writer that never comes.
    #[test]
    fn preview_of_a_fifo_returns_immediately() {
        let tmp = std::env::temp_dir().join(format!("arca-preview-fifo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let fifo = tmp.join("pipe.txt");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo available");
        assert!(status.success());

        let started = std::time::Instant::now();
        let preview = Preview::load(fifo.to_str().unwrap());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "previewing a FIFO must not block"
        );
        assert_eq!(preview.kind, PreviewKind::Special);
        assert_eq!(preview.subtitle, "Named pipe");
        assert!(preview.text.is_none());

        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
