//! Only local, explicitly supported raster images are decoded. Keep originals
//! in the vault, and downsample just the displayed copy.
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Cursor, Read},
    ops::Range,
    path::Path,
    sync::mpsc::{self, Receiver},
};

use eframe::egui::{self, ColorImage, Context, TextureHandle, Vec2};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    codecs::png::PngEncoder,
};

use crate::vault::Vault;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
const MAX_PREVIEWS: usize = 16;

fn read(file: File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("Choose an image smaller than 32 MiB."));
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> io::Result<(DynamicImage, &'static str)> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let ext = match reader.format() {
        Some(ImageFormat::Png) => "png",
        Some(ImageFormat::Jpeg) => "jpg",
        _ => return Err(io::Error::other("Choose a PNG or JPEG image.")),
    };
    let mut limits = Limits::default();
    limits.max_alloc = Some(160 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(io::Error::other)?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS || decoder.total_bytes() > 160 * 1024 * 1024 {
        return Err(io::Error::other("Choose an image under 32 megapixels."));
    }
    let orientation = decoder.orientation().map_err(io::Error::other)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(io::Error::other)?;
    image.apply_orientation(orientation);
    Ok((image, ext))
}

pub fn import(vault: &Vault, note: &Path, file: &Path) -> io::Result<String> {
    let bytes = read(File::open(file)?)?;
    let (_, ext) = decode(&bytes)?;
    let path = vault.attach(note, &bytes, ext)?;
    let alt = file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace(['[', ']', '\\', '\n', '\r'], " ");
    Ok(format!("![{alt}]({path})"))
}

pub fn paste(vault: &Vault, note: &Path, image: &ColorImage) -> io::Result<String> {
    let [w, h] = image.resolution();
    if w > 16384 || h > 16384 || w * h > MAX_PIXELS as usize {
        return Err(io::Error::other("Paste an image under 32 megapixels."));
    }
    let pixels: Vec<_> = image
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(&pixels, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .map_err(io::Error::other)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("Paste an image smaller than 32 MiB."));
    }
    let path = vault.attach(note, &bytes, "png")?;
    Ok(format!("![Image]({path})"))
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Target {
    pub path: String,
    pub wiki: bool,
}

pub struct Picture {
    pub range: Range<usize>,
    pub target: Target,
    pub texture: Option<TextureHandle>,
}

impl Picture {
    pub fn size(&self, width: f32) -> Option<Vec2> {
        let size = self.texture.as_ref()?.resolution_vec2();
        Some(size * (width / size.x).min(380.0 / size.y).min(1.0))
    }
}

fn thumbnail(file: File) -> io::Result<ColorImage> {
    let (image, _) = decode(&read(file)?)?;
    let image = if image.width() > 1420 || image.height() > 760 {
        image.thumbnail(1420, 760)
    } else {
        image
    };
    let rgba = image.into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}

/// One decode at a time, off the UI thread. Drop textures on tab changes.
/// Failed or oversized images retain their original, editable Markdown.
#[derive(Default)]
pub struct Previews {
    loaded: HashMap<Target, Option<TextureHandle>>,
    pending: Option<Decode>,
}

struct Decode {
    // Cleared when the editor leaves this document. The decoder still owns
    // the slot until it finishes, so tab switches cannot pile up decodes.
    target: Option<Target>,
    result: Receiver<Option<ColorImage>>,
}

impl Previews {
    pub fn clear(&mut self) {
        self.loaded.clear();
        if let Some(pending) = &mut self.pending {
            pending.target = None;
        }
        self.reap_discarded();
    }

    pub fn reap_discarded(&mut self) {
        if let Some(pending) = &self.pending
            && pending.target.is_none()
            && !matches!(pending.result.try_recv(), Err(mpsc::TryRecvError::Empty))
        {
            self.pending = None;
        }
    }

    pub fn update(
        &mut self,
        ctx: &Context,
        vault: &Vault,
        note: &Path,
        pictures: &mut [Picture],
    ) -> bool {
        if let Some(pending) = &self.pending {
            match pending.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    if let Some(target) = self.pending.take().and_then(|decode| decode.target)
                        && pictures
                            .iter()
                            .take(MAX_PREVIEWS)
                            .any(|p| p.target == target)
                    {
                        let texture = result.ok().flatten().map(|image| {
                            ctx.load_texture(&target.path, image, egui::TextureOptions::LINEAR)
                        });
                        self.loaded.insert(target, texture);
                    }
                }
            }
        }
        self.loaded.retain(|target, _| {
            pictures
                .iter()
                .take(MAX_PREVIEWS)
                .any(|p| p.target == *target)
        });
        let mut changed = false;
        for picture in pictures.iter_mut().take(MAX_PREVIEWS) {
            if picture.texture.is_some() {
                continue;
            }
            let target = &picture.target;
            if let Some(texture) = self.loaded.get(target) {
                changed |= texture.is_some();
                picture.texture.clone_from(texture);
            } else if self.pending.is_none() {
                let Ok(file) = vault.image_file(note, &target.path, target.wiki) else {
                    self.loaded.insert(target.clone(), None);
                    continue;
                };
                let (tx, rx) = mpsc::sync_channel(1);
                self.pending = Some(Decode {
                    target: Some(target.clone()),
                    result: rx,
                });
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(thumbnail(file).ok());
                    ctx.request_repaint();
                });
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tab_switch_discards_stale_image_and_waits_for_its_decoder() {
        let root = tempfile::tempdir().unwrap();
        let vault = Vault::open(root.path()).unwrap();
        let ctx = Context::default();
        let mut pictures = [Picture {
            range: 0..10,
            target: Target {
                path: "picture.png".into(),
                wiki: false,
            },
            texture: None,
        }];
        let (tx, rx) = mpsc::sync_channel(1);
        let mut previews = Previews {
            pending: Some(Decode {
                target: Some(pictures[0].target.clone()),
                result: rx,
            }),
            ..Default::default()
        };
        previews.clear();
        let note = Path::new("Other.md");
        assert!(!previews.update(&ctx, &vault, note, &mut pictures));
        assert!(previews.pending.is_some());
        assert!(previews.loaded.is_empty());

        tx.send(Some(ColorImage::filled([1, 1], egui::Color32::RED)))
            .unwrap();
        previews.reap_discarded();
        assert!(previews.pending.is_none());
        assert!(!previews.update(&ctx, &vault, note, &mut pictures));
        assert!(pictures[0].texture.is_none());

        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Some(ColorImage::filled([1, 1], egui::Color32::BLUE)))
            .unwrap();
        previews.pending = Some(Decode {
            target: Some(pictures[0].target.clone()),
            result: rx,
        });
        assert!(previews.update(&ctx, &vault, note, &mut pictures));
        assert!(pictures[0].texture.is_some());
        assert!(!previews.update(&ctx, &vault, note, &mut pictures));
    }

    #[test]
    fn pastes_imports_and_reuses_local_images_without_overwriting() {
        let root = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let note = vault.create("Nested/Note", None).unwrap().path;
        let image = ColorImage::filled([16, 12], egui::Color32::RED);
        let markup = paste(&vault, &note, &image).unwrap();
        let path = markup
            .strip_prefix("![Image](")
            .unwrap()
            .strip_suffix(')')
            .unwrap();
        assert!(path.starts_with("Attachments/"));
        let file = vault.image_file(&note, path, false).unwrap();
        assert_eq!(thumbnail(file).unwrap().resolution(), [16, 12]);
        assert_eq!(paste(&vault, &note, &image).unwrap(), markup);
        let stored = root.path().join("Nested").join(path);
        let imported = import(&vault, &note, &stored).unwrap();
        assert!(imported.ends_with(&format!("({path})")));
        fs::write(&stored, b"unrelated").unwrap();
        assert!(paste(&vault, &note, &image).is_err());
        assert!(import(&vault, &note, &stored).is_err());
        assert_eq!(fs::read(&stored).unwrap(), b"unrelated");
        vault.refresh().unwrap();
        assert_eq!(vault.files, [note]);
    }

    #[test]
    fn image_paths_are_bounded_by_the_vault() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let note = vault.create("Nested/Note", None).unwrap().path;
        fs::write(root.path().join("a b.jpg"), b"invalid").unwrap();
        let file = vault.image_file(&note, "../a%20b.jpg", false).unwrap();
        assert!(thumbnail(file).is_err());
        assert!(vault.image_file(&note, "a b.jpg", true).is_ok());
        for target in [
            "../../x.jpg",
            "https://example.org/img.png",
            "/tmp/x.png",
            "../.private.png",
            "%2e%2e/%2e%2e/x.png",
            "Note.md",
            "file:///etc/passwd",
        ] {
            assert!(vault.image_file(&note, target, false).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), root.path().join("Nested/Attachments"))
                .unwrap();
            fs::write(outside.path().join("a.png"), b"not inside vault").unwrap();
            assert!(vault.image_file(&note, "Attachments/a.png", false).is_err());
            assert!(vault.attach(&note, b"abc", "png").is_err());
            assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
        }
        drop(outside);
    }
}
