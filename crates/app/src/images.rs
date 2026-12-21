//! Loads pictures without holding up typing.
//!
//! Only the header is read while laying out, to get the size. Decoding happens
//! on another thread, scaled to the size shown, so drawing is a plain copy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use markdown_core::parse::Image;
use vello_cpu::Pixmap;

use crate::layout::{Picture, Rect};

type Key = (PathBuf, u32, u32);

pub struct Images {
    /// Folder that relative paths start from.
    folder: Option<PathBuf>,
    sizes: HashMap<PathBuf, Option<(f32, f32)>>,
    /// `None` while loading, or if it failed.
    pixels: HashMap<Key, Option<Arc<Pixmap>>>,
    sender: Sender<(Key, Option<Pixmap>)>,
    receiver: Receiver<(Key, Option<Pixmap>)>,
    /// Called from the loading thread when a picture is ready to draw.
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Images {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (sender, receiver) = channel();
        let (sizes, pixels) = Default::default();
        Self { folder: None, sizes, pixels, sender, receiver, wake }
    }

    pub fn set_document(&mut self, path: Option<&Path>) {
        self.folder = path.and_then(Path::parent).map(Path::to_owned);
        self.sizes.clear();
        self.pixels.clear();
    }

    /// Where the picture is on disk. Web addresses are not fetched.
    fn resolve(&self, src: &str) -> Option<PathBuf> {
        if src.is_empty() || src.contains("://") || src.starts_with("data:") {
            return None;
        }
        let decoded = src.replace("%20", " ");
        // Joining an absolute path, such as `C:\…`, replaces the folder.
        Some(self.folder.clone().unwrap_or_default().join(decoded))
    }

    /// Size on screen, in pixels, never wider than `available`.
    pub fn size(&mut self, image: &Image, available: f32, scale: f32) -> (f32, f32) {
        let natural = self.resolve(&image.src).and_then(|path| {
            *self.sizes.entry(path).or_insert_with_key(|path| {
                let (w, h) = image::image_dimensions(path).ok()?;
                (w > 0 && h > 0).then_some((w as f32, h as f32))
            })
        });
        let (nw, nh) = natural.unwrap_or((220.0, 64.0));
        let (w, h) = match (image.width, image.height) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) if natural.is_some() => (w, w * nh / nw),
            (Some(w), None) => (w, nh),
            (None, Some(h)) if natural.is_some() => (h * nw / nh, h),
            (None, Some(h)) => (nw, h),
            (None, None) => (nw, nh),
        };
        let share = if image.float.is_some() { 0.7 } else { 1.0 };
        let shrink = (available * share / (w * scale)).min(1.0);
        ((w * scale * shrink).round().max(1.0), (h * scale * shrink).round().max(1.0))
    }

    pub fn picture(&self, image: &Image, rect: Rect) -> Picture {
        let known = |p: &PathBuf| matches!(self.sizes.get(p), Some(Some(_)));
        let alt = if image.alt.is_empty() { image.src.clone() } else { image.alt.clone() };
        Picture { rect, path: self.resolve(&image.src).filter(known), alt }
    }

    /// Pixels at exactly this size, if ready. Starts loading them if not.
    pub fn pixels(&mut self, path: &Path, w: f32, h: f32) -> Option<Arc<Pixmap>> {
        while let Ok((key, pixmap)) = self.receiver.try_recv() {
            self.pixels.insert(key, pixmap.map(Arc::new));
        }
        let key = (path.to_owned(), w as u32, h as u32);
        if let Some(ready) = self.pixels.get(&key) {
            return ready.clone();
        }
        self.pixels.insert(key.clone(), None);
        let (sender, wake) = (self.sender.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let pixmap = decode(&key);
            if sender.send((key, pixmap)).is_ok() {
                wake();
            }
        });
        None
    }
}

fn decode((path, w, h): &Key) -> Option<Pixmap> {
    let (width, height) = (u16::try_from(*w).ok()?, u16::try_from(*h).ok()?);
    let source = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let filter = image::imageops::FilterType::CatmullRom;
    let mut pixels = image::imageops::resize(&source.into_rgba8(), *w, *h, filter).into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut pixmap = Pixmap::new(width, height);
    pixmap.data_as_u8_slice_mut().copy_from_slice(&pixels);
    pixmap.recompute_may_have_transparency();
    Some(pixmap)
}
