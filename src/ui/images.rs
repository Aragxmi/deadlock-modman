//! Pictures from GameBanana and from the data folder, with a copy on disk and one in memory.

use super::App;
use super::tasks::Lane;
use crate::config::{cache_dir, write_atomic};
use crate::service::Core;
use crate::{Result, err};
use eframe::egui::{Color32, ColorImage, Rect, Shape, TextureHandle, TextureOptions, Ui, Vec2, epaint::RectShape, pos2, vec2};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant, UNIX_EPOCH};

const MEMORY: usize = 128 * 1024 * 1024;
const DISK: u64 = 250 * 1024 * 1024;
/// Pictures load in these widths, so a change of the window size does not load them again.
const WIDTHS: [u32; 7] = [48, 128, 256, 400, 640, 1024, 1600];

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Url(String),
    File(PathBuf),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    source: Source,
    width: u32,
    blur: bool,
}

enum Slot {
    Loading,
    Ready { texture: TextureHandle, used: Instant },
    Failed(Instant),
}

#[derive(Default)]
pub struct Images {
    slots: HashMap<Key, Slot>,
    wanted: Vec<Key>,
}

#[derive(Clone, Copy)]
pub struct Look {
    pub radius: u8,
    pub blur: bool,
    /// Fill the space and cut the edges. If false, the whole picture is visible.
    pub cover: bool,
    /// A small picture can grow to the full space.
    pub grow: bool,
    pub opacity: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { radius: super::theme::RADIUS, blur: false, cover: true, grow: false, opacity: 1.0 }
    }
}

impl App {
    /// Paint a picture. Returns false while it is not there yet.
    pub fn paint_picture(&mut self, ui: &Ui, rect: Rect, source: &Source, look: Look) -> bool {
        if !ui.is_rect_visible(rect) {
            return true;
        }
        let wanted = (rect.width().max(rect.height() * 1.4) * ui.ctx().pixels_per_point()) as u32;
        let width = *WIDTHS.iter().find(|w| **w >= wanted).unwrap_or(&WIDTHS[WIDTHS.len() - 1]);
        let key = Key { source: source.clone(), width, blur: look.blur };
        match self.images.slots.get_mut(&key) {
            Some(Slot::Ready { texture, used }) => {
                *used = Instant::now();
                paint(ui, rect, texture, look);
                true
            }
            Some(Slot::Failed(at)) if at.elapsed() > Duration::from_secs(60) => {
                self.images.slots.remove(&key);
                false
            }
            Some(_) => {
                // Use another size until the right one is there.
                let near = |k: &&Key| k.source == key.source && k.blur == key.blur;
                let other = self.images.slots.iter().filter(|(k, _)| near(k)).find_map(|(_, s)| match s {
                    Slot::Ready { texture, .. } => Some(texture.clone()),
                    _ => None,
                });
                if let Some(texture) = &other {
                    paint(ui, rect, texture, look);
                }
                other.is_some()
            }
            None => {
                self.images.slots.insert(key.clone(), Slot::Loading);
                self.images.wanted.push(key);
                false
            }
        }
    }

    /// Load the pictures that this frame needs. The lane takes the newest request first,
    /// so the picture at the top of the window goes in last.
    pub fn load_pictures(&mut self) {
        for key in std::mem::take(&mut self.images.wanted).into_iter().rev() {
            let core = self.core.clone();
            let k = key.clone();
            self.tasks.run(Lane::Image, move || load(&core, &k), move |app, result| {
                let slot = match result {
                    Ok(image) => {
                        let texture = app.ctx.load_texture("picture", image, TextureOptions::LINEAR);
                        Slot::Ready { texture, used: Instant::now() }
                    }
                    Err(e) => {
                        log::info!("Picture: {e}");
                        Slot::Failed(Instant::now())
                    }
                };
                app.images.slots.insert(key, slot);
                app.images.trim();
            });
        }
    }
}

impl App {
    // For the tests.

    pub fn pictures_ready(&self) -> usize {
        self.images.slots.values().filter(|s| matches!(s, Slot::Ready { .. })).count()
    }

    pub fn pictures_waiting(&self) -> usize {
        self.images.slots.values().filter(|s| matches!(s, Slot::Loading)).count()
    }

    pub fn pictures_failed(&self) -> usize {
        self.images.slots.values().filter(|s| matches!(s, Slot::Failed(_))).count()
    }
}

impl Images {
    /// Forget a picture, for example after an update of the mod.
    pub fn forget(&mut self, source: &Source) {
        self.slots.retain(|k, _| k.source != *source);
    }

    fn trim(&mut self) {
        let mut ready: Vec<(Instant, usize, Key)> = self
            .slots
            .iter()
            .filter_map(|(k, s)| match s {
                Slot::Ready { texture, used } => Some((*used, texture.byte_size(), k.clone())),
                _ => None,
            })
            .collect();
        let mut total: usize = ready.iter().map(|r| r.1).sum();
        ready.sort_by_key(|r| r.0);
        for (used, bytes, key) in ready {
            // Never drop a picture that was on the screen just now.
            if total <= MEMORY || used.elapsed() < Duration::from_secs(2) {
                break;
            }
            total -= bytes;
            self.slots.remove(&key);
        }
    }
}

fn paint(ui: &Ui, rect: Rect, texture: &TextureHandle, look: Look) {
    let size = texture.resolution_vec2();
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let scale = rect.size() / size;
    let (rect, uv) = if look.cover {
        let part = scale / scale.max_elem();
        (rect, Rect::from_center_size(full.center(), vec2(part.x, part.y)))
    } else {
        (Rect::from_center_size(rect.center(), size * scale.min_elem().min(if look.grow { 20.0 } else { 1.6 })), full)
    };
    let tint = Color32::WHITE.gamma_multiply(look.opacity);
    let shape = RectShape::filled(rect, look.radius, tint).with_texture(texture.id(), uv);
    ui.painter().add(Shape::Rect(shape));
}

fn cache_path(url: &str) -> PathBuf {
    let name: String = Sha256::digest(url).iter().take(16).map(|b| format!("{b:02x}")).collect();
    cache_dir().join("images").join(name)
}

fn load(core: &Core, key: &Key) -> Result<ColorImage> {
    let read = |p: &PathBuf| std::fs::read(p).ok();
    let raw = match &key.source {
        Source::File(path) => read(path).ok_or_else(|| err!("{} is gone", path.display()))?,
        Source::Url(url) => {
            let path = cache_path(url);
            match read(&path) {
                Some(raw) => raw,
                None => {
                    let raw = core.gb.image(url)?;
                    let _ = write_atomic(&path, &raw, None);
                    raw
                }
            }
        }
    };
    let decoded = decode(&raw, key.width, key.blur);
    if let (Err(_), Source::Url(url)) = (&decoded, &key.source) {
        let _ = std::fs::remove_file(cache_path(url)); // do not keep a damaged copy
    }
    decoded
}

fn decode(raw: &[u8], width: u32, blur: bool) -> Result<ColorImage> {
    let bad = |e: &dyn std::fmt::Display| err!("The picture is damaged: {e}");
    let mut reader = image::ImageReader::new(Cursor::new(raw)).with_guessed_format().map_err(|e| bad(&e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().map_err(|e| bad(&e))?;
    let limit = Vec2::splat(width as f32);
    if blur {
        img = img.thumbnail(10, 10);
    } else if img.width() as f32 > limit.x || img.height() as f32 > limit.y * 2.0 {
        img = img.thumbnail(width, width * 2);
    }
    let img = img.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    if size.contains(&0) {
        return Err(err!("The picture is empty."));
    }
    Ok(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Delete the oldest pictures on disk when there are too many.
pub fn trim_disk() {
    let mut files: Vec<_> = std::fs::read_dir(cache_dir().join("images"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().unwrap_or(UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut total = 0;
    for (_, size, path) in files {
        total += size;
        if total > DISK {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_refuses() {
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::new(900, 300).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let raw = png.into_inner();
        assert_eq!(decode(&raw, 256, false).unwrap().resolution(), [256, 85]);
        assert!(decode(&raw, 256, true).unwrap().resolution()[0] <= 10);
        assert!(decode(&raw[..60], 256, false).is_err() && decode(b"<html>", 256, false).is_err() && decode(b"", 256, false).is_err());
    }
}
