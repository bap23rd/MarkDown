//! The box shown in place of an online picture that has not been loaded: where
//! things go in it. Layout needs its size, and the shell draws it.

use crate::layout::Rect;
use crate::settings::Online;

/// Why an online picture is not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Asks,
    /// The reader said no to this one.
    Refused,
    /// None are loaded, by the general rule.
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Load,
    Refuse,
    /// Every online picture in the document, this once.
    LoadAll,
    Options,
}

impl Choice {
    pub fn name(self) -> &'static str {
        match self {
            Choice::Load => "Load",
            Choice::Refuse => "Don't Load",
            Choice::LoadAll => "Load All in File",
            Choice::Options => "Options",
        }
    }

    fn width(self) -> f32 {
        match self {
            Choice::Load => 58.0,
            Choice::Refuse => 88.0,
            Choice::LoadAll => 120.0,
            Choice::Options => 70.0,
        }
    }

    fn offered(held: Held, rule: Online) -> &'static [Choice] {
        match (held, rule) {
            (Held::Never, _) => &[],
            (_, Online::AskDocument) => &[Choice::LoadAll, Choice::Options],
            (Held::Refused, _) => &[Choice::Load, Choice::LoadAll, Choice::Options],
            (Held::Asks, _) => &[Choice::Load, Choice::Refuse, Choice::LoadAll, Choice::Options],
        }
    }
}

const WIDTH: f32 = 430.0;
const PAD: f32 = 12.0;
pub const LINE: f32 = 19.0;
const BUTTON: f32 = 26.0;
const GAP: f32 = 6.0;

/// Places within the box, from its top left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub w: f32,
    pub h: f32,
    pub title: Rect,
    /// Room for a warning, if it needs one.
    pub warning: Option<Rect>,
    /// One line for the link, or two.
    pub link: Vec<Rect>,
    pub buttons: Vec<(Choice, Rect)>,
}

impl Card {
    /// `length` is how many characters the link has.
    pub fn new(length: usize, warn: bool, held: Held, rule: Online, available: f32, s: f32) -> Self {
        let w = (WIDTH * s).min(available).round();
        let inside = (w - 2.0 * PAD * s).max(1.0);
        let mut y = 8.0 * s;
        let mut line = || {
            let place = Rect { x: PAD * s, y: y.round(), w: inside, h: LINE * s };
            y += LINE * s;
            place
        };
        let title = line();
        let warning = warn.then(&mut line);
        // Characters are about this wide, which is near enough to choose.
        let lines = if length as f32 * 6.4 * s <= inside { 1 } else { 2 };
        let link = (0..lines).map(|_| line()).collect();
        y += 8.0 * s;
        let mut x = 0.0;
        let mut buttons = vec![];
        for choice in Choice::offered(held, rule) {
            let wide = (choice.width() * s).round().min(inside);
            if x > 0.0 && x + wide > inside {
                x = 0.0;
                y += (BUTTON + GAP) * s;
            }
            let place = Rect { x: (PAD * s + x).round(), y: y.round(), w: wide, h: (BUTTON * s).round() };
            buttons.push((*choice, place));
            x += wide + GAP * s;
        }
        if !buttons.is_empty() {
            y += BUTTON * s;
        }
        Self { w, h: (y + 11.0 * s).round(), title, warning, link, buttons }
    }
}
