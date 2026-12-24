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

use crate::assets::Barred;
use crate::card::{Card, Held};
use crate::layout::{Picture, Rect};
use crate::settings::Online;
use crate::{assets, web};

type Key = (PathBuf, u32, u32);

/// Which pictures one document may fetch from elsewhere: the general rule, and
/// what has been answered about this document while it is open.
#[derive(Clone, Debug, Default)]
pub struct Access {
    pub rule: Online,
    /// All of them, until it is closed.
    pub all: bool,
    pub links: HashMap<String, bool>,
}

impl Access {
    pub fn allows(&self, src: &str) -> bool {
        match self.rule {
            Online::Never => false,
            Online::Always => true,
            _ => self.links.get(src).copied().unwrap_or(self.all),
        }
    }

    fn held(&self, src: &str) -> Option<Held> {
        match self.rule {
            _ if self.allows(src) => None,
            Online::Never => Some(Held::Never),
            _ if self.links.contains_key(src) => Some(Held::Refused),
            _ => Some(Held::Asks),
        }
    }

    pub fn allow_all(&mut self) {
        self.all = true;
        self.links.clear();
    }

    /// A new rule. What was refused may be asked about again.
    pub fn set_rule(&mut self, rule: Online) {
        self.rule = rule;
        self.links.retain(|_, yes| *yes);
    }
}

pub struct Images {
    /// Folder that relative paths start from.
    folder: Option<PathBuf>,
    barred: Barred,
    sizes: HashMap<PathBuf, Option<(f32, f32)>>,
    /// `None` while loading, or if it failed.
    pixels: HashMap<Key, Option<Arc<Pixmap>>>,
    sender: Sender<(Key, Option<Pixmap>)>,
    receiver: Receiver<(Key, Option<Pixmap>)>,
    /// Called from the loading thread when a picture is ready to draw.
    wake: Arc<dyn Fn() + Send + Sync>,
    /// May pictures be fetched from elsewhere?
    access: Access,
    /// Has the document any such picture, and how many had arrived when last
    /// asked.
    wants_web: bool,
    seen: u64,
}

impl Images {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (sender, receiver) = channel();
        let (sizes, pixels) = Default::default();
        let (folder, barred, access) = Default::default();
        let (wants_web, seen) = (false, 0);
        Self { folder, barred, sizes, pixels, sender, receiver, wake, access, wants_web, seen }
    }

    /// The document's relative links now start from `folder`.
    pub fn set_folder(&mut self, folder: Option<&Path>) {
        self.folder = folder.map(Path::to_owned);
        self.sizes.clear();
        self.pixels.clear();
    }

    /// Links not to follow.
    pub fn set_barred(&mut self, barred: Barred) {
        self.barred = barred;
    }

    pub fn set_access(&mut self, access: Access) {
        self.access = access;
    }

    /// Why this is not loaded, for one that is online and not allowed.
    pub fn held(&self, src: &str) -> Option<Held> {
        self.is_online(src).then(|| self.access.held(src)).flatten()
    }

    /// The box that asks about a picture, if one does.
    pub fn card(&self, src: &str, available: f32, scale: f32) -> Option<Card> {
        let held = self.held(src).filter(|held| *held != Held::Never)?;
        let length = web::spelt_out(src).len();
        Some(Card::new(length, !web::is_web(src), held, self.access.rule, available, scale))
    }

    /// Would showing this mean contacting another computer?
    pub fn is_online(&self, src: &str) -> bool {
        web::is_web(src) || assets::share(src, self.folder.as_deref()).is_some()
    }

    /// Has a picture from the web arrived since this was last asked?
    pub fn arrived(&mut self) -> bool {
        let now = web::arrivals();
        self.wants_web && std::mem::replace(&mut self.seen, now) != now
    }

    /// Where the picture is on disk.
    pub fn resolve(&self, src: &str) -> Option<PathBuf> {
        if web::is_web(src) {
            return self.access.allows(src).then(|| web::file(src, &self.wake)).flatten();
        }
        if let Some(path) = assets::share(src, self.folder.as_deref()) {
            return self.access.allows(src).then(|| web::shared(&path, &self.wake)).flatten();
        }
        if self.barred.contains(src) {
            return None;
        }
        assets::resolve(src, self.folder.as_deref())
    }

    /// Size on screen, in pixels, never wider than `available`.
    pub fn size(&mut self, image: &Image, available: f32, scale: f32) -> (f32, f32) {
        self.wants_web |= self.is_online(&image.src);
        let share = if image.float.is_some() { 0.7 } else { 1.0 };
        // Its own size is for the picture, not for a question about it.
        if let Some(card) = self.card(&image.src, available * share, scale) {
            return (card.w, card.h);
        }
        let natural = self.resolve(&image.src).and_then(|path| {
            *self.sizes.entry(path).or_insert_with_key(|path| {
                // By what it holds: a download has no extension.
                let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
                let (w, h) = reader.into_dimensions().ok()?;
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
        let shrink = (available * share / (w * scale)).min(1.0);
        ((w * scale * shrink).round().max(1.0), (h * scale * shrink).round().max(1.0))
    }

    pub fn picture(&self, image: &Image, rect: Rect) -> Picture {
        let known = |p: &PathBuf| matches!(self.sizes.get(p), Some(Some(_)));
        let alt = if image.alt.is_empty() { image.src.clone() } else { image.alt.clone() };
        let held = self.held(&image.src);
        Picture { id: 0, rect, path: self.resolve(&image.src).filter(known), alt, held }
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
