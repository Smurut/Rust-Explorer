//! Lightweight file preview.
//!
//! * Work happens on a worker thread; the UI thread only uploads the finished texture.
//! * Loads are debounced, so arrowing through a folder doesn't decode every file.
//! * Files are never read whole: text is capped, images are size-limited and downscaled.
//! * Only one preview is kept; replacing it frees the old texture.

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use crate::filesystem::{Entry, FileKind};

/// Don't even try to decode images bigger than this on disk.
const MAX_IMAGE_BYTES: u64 = 40 * 1024 * 1024;
/// Longest side of the preview texture; larger images are downscaled.
const MAX_PREVIEW_SIDE: u32 = 900;
/// At most this many bytes of a text file are read.
const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_TEXT_LINES: usize = 500;
const DEBOUNCE: Duration = Duration::from_millis(140);
/// Folder item counts stop here so a huge folder can't stall the worker.
const MAX_COUNTED_ITEMS: usize = 10_000;

enum Loaded {
    Image {
        image: egui::ColorImage,
        width: u32,
        height: u32,
    },
    Text {
        content: String,
        truncated: bool,
    },
    Folder {
        items: usize,
        capped: bool,
    },
    Unsupported(String),
    Failed(String),
}

pub enum PreviewState {
    Empty,
    Loading,
    Image {
        texture: egui::TextureHandle,
        width: u32,
        height: u32,
    },
    Text {
        content: String,
        truncated: bool,
    },
    Folder {
        items: usize,
        capped: bool,
    },
    Unsupported(String),
    Failed(String),
}

pub struct PreviewManager {
    target: Option<PathBuf>,
    pending: Option<(PathBuf, Instant)>,
    request_id: u64,
    rx: Option<Receiver<(u64, Loaded)>>,
    pub state: PreviewState,
}

impl PreviewManager {
    pub fn new() -> Self {
        Self {
            target: None,
            pending: None,
            request_id: 0,
            rx: None,
            state: PreviewState::Empty,
        }
    }

    /// Tells the manager which single item is selected (None = nothing/multiple).
    /// The actual load starts after the selection has been stable for a moment.
    pub fn set_target(&mut self, entry: Option<&Entry>, ctx: &egui::Context) {
        match entry {
            None => {
                if self.target.is_some() {
                    self.clear();
                }
            }
            Some(entry) => {
                if self.target.as_deref() == Some(entry.path.as_path()) {
                    return;
                }
                self.target = Some(entry.path.clone());
                self.request_id += 1;
                self.rx = None;
                self.state = PreviewState::Loading;
                self.pending = Some((entry.path.clone(), Instant::now()));
                ctx.request_repaint_after(DEBOUNCE);
            }
        }
    }

    pub fn clear(&mut self) {
        self.target = None;
        self.pending = None;
        self.rx = None;
        self.request_id += 1;
        self.state = PreviewState::Empty; // drops the texture handle, freeing GPU memory
    }

    /// Call once per frame while the preview panel is visible.
    pub fn update(&mut self, ctx: &egui::Context) {
        if let Some((path, since)) = &self.pending {
            let waited = since.elapsed();
            if waited >= DEBOUNCE {
                let path = path.clone();
                self.pending = None;
                self.spawn_load(path, ctx);
            } else {
                ctx.request_repaint_after(DEBOUNCE - waited);
            }
        }

        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok((id, loaded)) if id == self.request_id => {
                self.rx = None;
                self.state = match loaded {
                    Loaded::Image {
                        image,
                        width,
                        height,
                    } => PreviewState::Image {
                        texture: ctx.load_texture("preview", image, egui::TextureOptions::LINEAR),
                        width,
                        height,
                    },
                    Loaded::Text { content, truncated } => {
                        PreviewState::Text { content, truncated }
                    }
                    Loaded::Folder { items, capped } => PreviewState::Folder { items, capped },
                    Loaded::Unsupported(reason) => PreviewState::Unsupported(reason),
                    Loaded::Failed(message) => PreviewState::Failed(message),
                };
            }
            Ok(_) => {}
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.state = PreviewState::Failed("The preview could not be generated.".into());
            }
        }
    }

    fn spawn_load(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let id = self.request_id;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = load_preview(&path);
            let _ = tx.send((id, result));
            ctx.request_repaint();
        });
    }
}

fn load_preview(path: &Path) -> Loaded {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) => return Loaded::Failed(crate::filesystem::friendly_error(&e, path)),
    };

    if meta.is_dir() {
        return match fs::read_dir(path) {
            Ok(reader) => {
                let items = reader.take(MAX_COUNTED_ITEMS + 1).count();
                Loaded::Folder {
                    items: items.min(MAX_COUNTED_ITEMS),
                    capped: items > MAX_COUNTED_ITEMS,
                }
            }
            Err(e) => Loaded::Failed(crate::filesystem::friendly_error(&e, path)),
        };
    }

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = FileKind::from_extension(&ext);

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp") {
        return load_image(path, meta.len());
    }

    // Known text/code types, or unknown types that sniff as text.
    let known_text = matches!(kind, FileKind::Text | FileKind::Code);
    if known_text || kind == FileKind::Other {
        match read_text(path, known_text) {
            Ok(Some((content, truncated))) => return Loaded::Text { content, truncated },
            Ok(None) => {}
            Err(e) => return Loaded::Failed(crate::filesystem::friendly_error(&e, path)),
        }
    }
    Loaded::Unsupported("No preview available for this file type.".into())
}

fn load_image(path: &Path, size: u64) -> Loaded {
    if size > MAX_IMAGE_BYTES {
        return Loaded::Unsupported(format!(
            "Image is too large to preview ({}). Limit: {}.",
            crate::filesystem::format_size(size),
            crate::filesystem::format_size(MAX_IMAGE_BYTES)
        ));
    }
    let decode = || -> Result<Loaded, image::ImageError> {
        let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
        // Refuse decompression bombs: cap decoded allocation and dimensions.
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(256 * 1024 * 1024);
        limits.max_image_width = Some(20_000);
        limits.max_image_height = Some(20_000);
        reader.limits(limits);
        let decoded = reader.decode()?;
        let (width, height) = (decoded.width(), decoded.height());
        let scaled = if width.max(height) > MAX_PREVIEW_SIDE {
            decoded.thumbnail(MAX_PREVIEW_SIDE, MAX_PREVIEW_SIDE)
        } else {
            decoded
        };
        let rgba = scaled.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        Ok(Loaded::Image {
            image: egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
            width,
            height,
        })
    };
    match decode() {
        Ok(loaded) => loaded,
        Err(e) => Loaded::Failed(format!("Can't decode this image: {e}")),
    }
}

/// Reads at most `MAX_TEXT_BYTES`. Returns Ok(None) if the file looks binary.
fn read_text(path: &Path, trust_extension: bool) -> std::io::Result<Option<(String, bool)>> {
    let file = File::open(path)?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buffer = Vec::with_capacity(MAX_TEXT_BYTES.min(total as usize + 1));
    file.take(MAX_TEXT_BYTES as u64).read_to_end(&mut buffer)?;

    // NUL bytes almost never occur in text. Known text extensions get the benefit of the doubt
    // only when the file is mostly free of them (UTF-16 logs, for instance, are decoded below).
    let nul_count = buffer.iter().filter(|&&b| b == 0).count();
    let looks_utf16 = buffer.starts_with(&[0xFF, 0xFE]) || buffer.starts_with(&[0xFE, 0xFF]);
    if !looks_utf16 && nul_count > 0 && (!trust_extension || nul_count * 20 > buffer.len()) {
        return Ok(None);
    }

    let text = if looks_utf16 {
        let little_endian = buffer.starts_with(&[0xFF, 0xFE]);
        let units: Vec<u16> = buffer[2..]
            .chunks_exact(2)
            .map(|pair| {
                if little_endian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&buffer).into_owned()
    };

    let mut truncated = total as usize > MAX_TEXT_BYTES;
    let mut content = String::new();
    for (count, line) in text.lines().enumerate() {
        if count >= MAX_TEXT_LINES {
            truncated = true;
            break;
        }
        content.push_str(line);
        content.push('\n');
    }
    Ok(Some((content, truncated)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rx_prev_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn text_is_truncated_and_binary_rejected() {
        let dir = scratch("text");
        let big = "line\n".repeat(100_000);
        fs::write(dir.join("big.txt"), &big).unwrap();
        match load_preview(&dir.join("big.txt")) {
            Loaded::Text { content, truncated } => {
                assert!(truncated);
                assert!(content.lines().count() <= MAX_TEXT_LINES);
            }
            _ => panic!("expected text"),
        }
        fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3, 0, 0, 255, 0]).unwrap();
        assert!(matches!(
            load_preview(&dir.join("blob.bin")),
            Loaded::Unsupported(_)
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn images_are_downscaled() {
        let dir = scratch("img");
        let path = dir.join("wide.png");
        image::RgbaImage::from_pixel(2000, 1000, image::Rgba([10, 120, 240, 255]))
            .save(&path)
            .unwrap();
        match load_preview(&path) {
            Loaded::Image {
                image,
                width,
                height,
            } => {
                assert_eq!((width, height), (2000, 1000));
                assert!(image.width() <= MAX_PREVIEW_SIDE as usize);
            }
            _ => panic!("expected image"),
        }
        fs::write(dir.join("broken.jpg"), b"not really a jpeg").unwrap();
        assert!(matches!(
            load_preview(&dir.join("broken.jpg")),
            Loaded::Failed(_)
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_and_missing_files() {
        let dir = scratch("dir");
        fs::write(dir.join("a"), b"1").unwrap();
        assert!(matches!(
            load_preview(&dir),
            Loaded::Folder {
                items: 1,
                capped: false
            }
        ));
        assert!(matches!(load_preview(&dir.join("nope")), Loaded::Failed(_)));
        let _ = fs::remove_dir_all(&dir);
    }
}
