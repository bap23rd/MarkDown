//! Asking about online pictures, in the place of each.

use std::time::Instant;

use super::{DOUBLE_CLICK, ONLINE, OpenMenu, Shell, Tab, Target};
use crate::card::{Choice, Held};
use crate::layout::Rect;
use crate::paint::Painter;
use crate::settings::Online;
use crate::{assets, web};

const SMALL: f32 = 11.5;

impl Tab {
    /// Tell every view what may be loaded, and lay it out again.
    fn apply_access(&mut self) {
        let access = self.access.clone();
        for editor in self.editors() {
            editor.images.set_access(access.clone());
            editor.forget_layouts();
        }
    }

    /// Where an online picture is: the site or computer.
    fn site(&self, link: &str) -> String {
        match assets::share(link, self.file.folder()) {
            Some(path) => format!("network computer {}", server(&path.to_string_lossy())),
            None => web::site(link).map_or("an unknown site".into(), |s| web::spelt_out(&s)),
        }
    }
}

impl Shell {
    pub(super) fn set_online(&mut self, rule: Online) {
        self.settings.online = rule;
        self.settings.save();
        web::retry();
        for tab in &mut self.tabs {
            tab.access.set_rule(rule);
            tab.apply_access();
        }
    }

    /// The addresses of the pictures on screen that ask to be loaded.
    pub fn asking(&self) -> &[String] {
        &self.asking
    }

    pub(super) fn choose_online(&mut self, choice: Choice, i: usize) {
        if choice == Choice::Options {
            let target = Some(Target::Online(choice, i));
            let button = self.hot.iter().rfind(|(_, t)| Some(*t) == target).map(|(r, _)| *r);
            if let Some(button) = button {
                self.context = (button.x, button.y + button.h);
                self.menu = Some(OpenMenu { which: ONLINE, item: None });
            }
            return;
        }
        // An answer moves the page, which can bring another picture's button
        // under the mouse: a double click must not answer both.
        if self.answered.is_some_and(|t| t.elapsed() < DOUBLE_CLICK) {
            return;
        }
        let Some(link) = self.asking.get(i).cloned() else { return };
        self.answered = Some(Instant::now());
        let tab = self.tab();
        match choice {
            Choice::LoadAll => tab.access.allow_all(),
            _ => drop(tab.access.links.insert(link, choice == Choice::Load)),
        }
        tab.apply_access();
    }

    /// Fill in the boxes that stand for online pictures.
    pub(super) fn draw_asking(&mut self, painter: &mut Painter) {
        self.asking.clear();
        let (page, other) = (self.page(), self.other_page());
        let scale = self.ui.scale;
        let tab = &mut self.tabs[self.active];
        let mut boxes = vec![];
        for (editor, place) in tab.editors().zip([Some(page), other]) {
            let Some(place) = place.filter(|_| !editor.engine.source_mode) else { continue };
            let onto = |r: Rect, scroll: f32| Rect { x: place.x + r.x, y: place.y + r.y - scroll, ..r };
            for (_, link, rect, seen) in editor.asking() {
                let Some(card) = editor.images.card(&link, rect.w, scale) else { continue };
                let held = editor.images.held(&link);
                let (rect, seen) = (onto(rect, editor.scroll), onto(seen, editor.scroll));
                if let Some(seen) = overlap(rect, overlap(seen, place).unwrap_or_default()) {
                    boxes.push((link, card, held, rect, seen));
                }
            }
        }
        let theme = self.ui.theme;
        for (link, card, held, rect, seen) in boxes {
            let i = self.asking.len();
            let site = self.tabs[self.active].site(&link);
            let title = match held {
                Some(Held::Refused) => format!("Not loaded, from {site}"),
                _ => format!("Online picture from {site}"),
            };
            let at = |r: Rect| Rect { x: rect.x + r.x, y: rect.y + r.y, ..r };
            painter.clip(seen, |painter| {
                let thick = self.px(1.0);
                painter.rounded(rect, self.px(6.0), theme.border);
                let inner = Rect {
                    x: rect.x + thick,
                    y: rect.y + thick,
                    w: rect.w - 2.0 * thick,
                    h: rect.h - 2.0 * thick,
                };
                painter.rounded(inner, self.px(5.0), theme.panel);
                let title = self.fit(&title, card.title.w);
                self.label(painter, &title, at(card.title).x, at(card.title), false);
                if let Some(place) = card.warning {
                    let words = self.fit("Loading it may send that computer your Windows sign-in.", place.w);
                    self.label(painter, &words, at(place).x, at(place), false);
                }
                let mut rest = web::spelt_out(&link);
                for (n, place) in card.link.iter().enumerate() {
                    let mut shown = self.fit(&rest, place.w);
                    if n + 1 < card.link.len() && shown != rest {
                        // Carry on, on the next line. An address is all ASCII.
                        shown.truncate(shown.trim_end_matches('…').len());
                        rest = rest.split_off(shown.len());
                    } else {
                        rest.clear();
                    }
                    let place = at(*place);
                    let layout = self.ui.label(&shown, SMALL, theme.muted);
                    let y = (place.y + (place.h - layout.height()) / 2.0).round();
                    painter.text(&layout, place.x, y, theme.muted);
                }
                for (choice, place) in card.buttons {
                    let place = at(place);
                    self.push_button(painter, choice.name(), place, Target::Online(choice, i));
                    // Only what shows can be clicked.
                    if let Some((area, _)) = self.hot.last_mut() {
                        *area = overlap(place, seen).unwrap_or_default();
                    }
                }
            });
            self.asking.push(link);
        }
    }
}

fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    (w > 0.0 && h > 0.0).then_some(Rect { x, y, w, h })
}

/// The computer a `\\\\server\\share` path leads to.
fn server(path: &str) -> String {
    let parts = path.split(['\\', '/']);
    let mut names = parts.filter(|p| !p.is_empty() && *p != "?" && !p.eq_ignore_ascii_case("UNC"));
    web::spelt_out(names.next().unwrap_or(""))
}
