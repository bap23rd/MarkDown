//! The row of formatting buttons, which can be hidden.
//!
//! Buttons come in groups. When the window is too narrow for all of them, whole
//! groups collapse into one button that drops down a menu, the ones used least
//! first. A group with more commands than buttons has an arrow for that menu
//! even when there is room.

use super::{Custom, Command, Format, Item, MENUS, Rect, Shell, TEXT, Target, icons};
use crate::editor::{OTHER, COLOURS, HIGHLIGHTS, LETTER_SPACINGS, LINE_SPACINGS};
use crate::paint::Painter;
use crate::theme::Color;

pub(super) const HEIGHT: f32 = 40.0;
const SIZE: f32 = 28.0;
const GAP: f32 = 2.0;

struct Group {
    name: &'static str,
    icon: &'static str,
    buttons: &'static [Command],
    /// How many of them stay when the group collapses.
    keep: usize,
    /// Show the arrow even when there is room for the buttons.
    more: bool,
    /// No dividing line before it.
    joined: bool,
    /// What drops down; `None` is a dividing line.
    menu: &'static [Option<Command>],
}

const fn format(format: Format) -> Command {
    Command::Format(format)
}

const TEXT_STYLE: usize = 0;
const HEADINGS: usize = 4;
const LISTS: usize = 5;
const BLOCKS: usize = 6;
const INSERT: usize = 7;
const TABLE: usize = 8;
const SPACING: usize = 3;

/// A menu of the values a style can take, headed by the way to remove it.
macro_rules! values {
    ($format:ident, $list:ident, $($i:literal)*) => {
        &[
            Some(format(Format::$format(None))),
            None,
            $(Some(format(Format::$format(Some($list[$i].0))))),*,
            None,
            Some(Command::Custom(Custom::$format)),
        ]
    };
}

const GROUPS: [Group; 9] = [
    Group {
        name: "Text Style",
        icon: icons::TEXT,
        buttons: &[format(Format::Bold), format(Format::Italic), format(Format::Strike)],
        keep: 2,
        more: true,
        joined: false,
        menu: &[
            Some(format(Format::Strike)),
            Some(format(Format::Underline)),
            Some(format(Format::Code)),
            Some(format(Format::Superscript)),
            Some(format(Format::Subscript)),
        ],
    },
    // Menus only.
    Group {
        name: "Colour",
        icon: icons::COLOUR,
        buttons: &[],
        keep: 0,
        more: false,
        joined: false,
        menu: values!(Colour, COLOURS, 0 1 2 3 4 5 6),
    },
    Group {
        name: "Highlight",
        icon: icons::HIGHLIGHT,
        buttons: &[],
        keep: 0,
        more: false,
        joined: true,
        menu: values!(Highlight, HIGHLIGHTS, 0 1 2 3 4),
    },
    Group {
        name: "Spacing",
        icon: icons::SPACING,
        buttons: &[],
        keep: 0,
        more: false,
        joined: true,
        // Letters first, then lines; each list is headed by the way back.
        menu: &[
            Some(format(Format::LetterSpacing(None))),
            Some(format(Format::LetterSpacing(Some(LETTER_SPACINGS[0].0)))),
            Some(format(Format::LetterSpacing(Some(LETTER_SPACINGS[1].0)))),
            Some(format(Format::LetterSpacing(Some(LETTER_SPACINGS[2].0)))),
            Some(format(Format::LetterSpacing(Some(LETTER_SPACINGS[3].0)))),
            Some(Command::Custom(Custom::Letters)),
            None,
            Some(format(Format::LineSpacing(None))),
            Some(format(Format::LineSpacing(Some(LINE_SPACINGS[0].0)))),
            Some(format(Format::LineSpacing(Some(LINE_SPACINGS[1].0)))),
            Some(format(Format::LineSpacing(Some(LINE_SPACINGS[2].0)))),
            Some(format(Format::LineSpacing(Some(LINE_SPACINGS[3].0)))),
            Some(Command::Custom(Custom::Lines)),
        ],
    },
    Group {
        name: "Headings",
        icon: icons::HEADING,
        buttons: &[
            format(Format::Heading(1)),
            format(Format::Heading(2)),
            format(Format::Heading(3)),
        ],
        keep: 0,
        more: true,
        joined: false,
        menu: &[
            Some(format(Format::Heading(0))),
            None,
            Some(format(Format::Heading(1))),
            Some(format(Format::Heading(2))),
            Some(format(Format::Heading(3))),
            Some(format(Format::Heading(4))),
            Some(format(Format::Heading(5))),
            Some(format(Format::Heading(6))),
        ],
    },
    Group {
        name: "Lists",
        icon: icons::BULLETS,
        buttons: &[format(Format::Bullets), format(Format::Numbers), format(Format::Tasks)],
        keep: 0,
        more: false,
        joined: false,
        menu: &[
            Some(format(Format::Bullets)),
            Some(format(Format::Numbers)),
            Some(format(Format::Tasks)),
        ],
    },
    // Collapses together with the next group, into its menu.
    Group {
        name: "",
        icon: "",
        buttons: &[format(Format::Quote), format(Format::CodeBlock), format(Format::Divider)],
        keep: 0,
        more: false,
        joined: false,
        menu: &[],
    },
    Group {
        name: "Insert",
        icon: icons::INSERT,
        buttons: &[
            format(Format::Link),
            Command::Picture,
            format(Format::Table),
            Command::AddComment,
        ],
        keep: 0,
        more: true,
        joined: false,
        menu: &[
            Some(format(Format::Link)),
            Some(Command::Picture),
            Some(format(Format::Table)),
            Some(Command::AddComment),
            None,
            Some(format(Format::LineBreak)),
            Some(format(Format::Quote)),
            Some(format(Format::CodeBlock)),
            Some(format(Format::Divider)),
            Some(format(Format::Dropdown)),
        ],
    },
    // Only shown with the cursor in a table.
    Group {
        name: "Table",
        icon: icons::TABLE,
        buttons: &[format(Format::Row), format(Format::Column)],
        keep: 0,
        more: false,
        joined: false,
        menu: &[Some(format(Format::Row)), Some(format(Format::Column))],
    },
];

/// Groups to collapse, in order, until the rest fits.
const COLLAPSE: [&[usize]; 5] = [&[BLOCKS, INSERT], &[TABLE], &[TEXT_STYLE], &[LISTS], &[HEADINGS]];

/// Groups with no buttons of their own are always a menu.
fn closed(g: usize, collapsed: &[bool; GROUPS.len()]) -> bool {
    collapsed[g] || GROUPS[g].buttons.is_empty()
}

#[derive(Clone, Copy)]
enum Part {
    Button(Command),
    /// A collapsed group.
    Drop(usize),
    /// Opens the menu of a group whose buttons are shown.
    Arrow(usize),
    Line,
}

impl Part {
    fn width(self) -> f32 {
        match self {
            Part::Button(_) => SIZE,
            Part::Drop(_) => 40.0,
            Part::Arrow(_) => 15.0,
            Part::Line => 9.0,
        }
    }
}

fn parts(collapsed: [bool; GROUPS.len()], in_table: bool) -> Vec<Part> {
    let mut parts = vec![];
    for (g, group) in GROUPS.iter().enumerate() {
        if (g == TABLE && !in_table) || (g == BLOCKS && collapsed[g]) {
            continue;
        }
        if g > 0 && !group.joined {
            parts.push(Part::Line);
        }
        let shown = if collapsed[g] { group.keep } else { group.buttons.len() };
        parts.extend(group.buttons[..shown].iter().map(|c| Part::Button(*c)));
        if closed(g, &collapsed) {
            parts.push(Part::Drop(g));
        } else if group.more {
            parts.push(Part::Arrow(g));
        }
    }
    parts
}

/// The parts that fit in `width`. Room is kept for the table buttons, so that
/// nothing moves when the cursor enters a table.
fn arranged(width: f32, in_table: bool) -> Vec<Part> {
    let mut collapsed = [false; GROUPS.len()];
    for groups in COLLAPSE {
        let all = parts(collapsed, true);
        if all.iter().map(|p| p.width() + GAP).sum::<f32>() <= width {
            break;
        }
        groups.iter().for_each(|g| collapsed[*g] = true);
    }
    parts(collapsed, in_table)
}

impl Shell {
    pub(super) fn draw_toolbar(&mut self, painter: &mut Painter) {
        if !self.settings.toolbar {
            return;
        }
        let theme = self.ui.theme;
        let bar = Rect { x: 0.0, y: self.toolbar_top(), w: self.width, h: self.px(HEIGHT) };
        let thin = self.px(1.0);
        painter.fill(bar, theme.panel);
        painter.fill(Rect { h: thin, ..bar }, theme.border);
        painter.fill(Rect { y: bar.y + bar.h - thin, h: thin, ..bar }, theme.border);
        self.hot.push((bar, Target::Nothing));

        let mut on = self.tabs[self.active].editor.formats();
        // Says that the cursor is in a table, not that a button is on.
        let in_table = on.contains(&Format::Row);
        on.retain(|f| *f != Format::Row);
        let is_on = |command: &Command| matches!(command, Command::Format(f) if on.contains(f));
        let open = self.menu.as_ref().map(|m| m.which);
        let (margin, size) = (self.px(8.0), self.px(SIZE));
        let top = bar.y + ((bar.h - size) / 2.0).floor();
        let room = (self.width - 2.0 * margin) / self.ui.scale;
        let mut x = margin;
        for part in arranged(room, in_table) {
            let area = Rect { x, y: top, w: self.px(part.width()), h: size };
            x += area.w + self.px(GAP);
            let (target, lit) = match part {
                Part::Line => {
                    let y = top + self.px(5.0);
                    let x = area.x + (area.w / 2.0).floor();
                    let line = Rect { x, y, w: thin, h: size - self.px(10.0) };
                    painter.fill(line, theme.border);
                    continue;
                }
                Part::Button(command) => (Target::Tool(command), is_on(&command)),
                Part::Drop(g) => {
                    (Target::Menu(MENUS.len() + g), GROUPS[g].menu.iter().flatten().any(is_on))
                }
                Part::Arrow(g) => {
                    let hidden = |c: &&Command| !GROUPS[g].buttons.contains(c);
                    let lit = GROUPS[g].menu.iter().flatten().filter(hidden).any(is_on);
                    (Target::Menu(MENUS.len() + g), lit)
                }
            };
            let is_open = matches!(target, Target::Menu(which) if open == Some(which));
            if lit || is_open || self.hover == Some(target) {
                painter.rounded(area, self.px(4.0), theme.active);
            }
            let square = Rect { w: size, ..area };
            match part {
                Part::Button(command) => self.icon(painter, icon(command), square, theme.text),
                Part::Drop(g) => {
                    // Show which one is on, if any.
                    let current = GROUPS[g].menu.iter().flatten().find(|c| is_on(c));
                    let shown = current.filter(|_| matches!(g, HEADINGS | LISTS));
                    let shown = shown.map_or(GROUPS[g].icon, |c| icon(*c));
                    self.icon(painter, shown, square, theme.text);
                }
                _ => {}
            }
            if !matches!(part, Part::Button(_)) {
                let arrow = Rect { x: area.x + area.w - self.px(15.0), w: self.px(15.0), ..area };
                self.icon(painter, icons::ARROW, arrow, theme.muted);
            }
            self.hot.push((area, target));
        }
    }

    fn icon(&self, painter: &mut Painter, path: &str, area: Rect, color: Color) {
        let size = self.px(16.0);
        let x = area.x + ((area.w - size) / 2.0).floor();
        let y = area.y + ((area.h - size) / 2.0).floor();
        painter.icon(path, x, y, size, color);
    }

    /// What drops down from a group.
    pub(super) fn dropdown(&self, group: usize) -> Vec<Item> {
        let editor = &self.tabs[self.active].editor;
        let on = editor.formats();
        let special = |f: &Format| matches!(f, Format::Heading(_) | Format::CodeBlock | Format::Row);
        let plain = !editor.engine.source_mode && !on.iter().any(special);
        let entry = |command: &Command| {
            let (label, keys) = self.name_of(*command).unwrap_or_default();
            let checked = match command {
                Command::Format(Format::Heading(0)) => plain,
                Command::Format(Format::Row) => false,
                // The ways back are on when nothing else is.
                Command::Format(Format::Colour(None)) => !on.iter().any(|f| matches!(f, Format::Colour(_))),
                Command::Format(Format::Highlight(None)) => {
                    !on.iter().any(|f| matches!(f, Format::Highlight(_)))
                }
                Command::Format(Format::LetterSpacing(None)) => {
                    !on.iter().any(|f| matches!(f, Format::LetterSpacing(_)))
                }
                Command::Format(Format::LineSpacing(None)) => {
                    !on.iter().any(|f| matches!(f, Format::LineSpacing(_)))
                }
                Command::Format(format) => on.contains(format),
                // On for a value the list does not have.
                Command::Custom(custom) => on.contains(&match custom {
                    Custom::Colour => Format::Colour(Some(OTHER)),
                    Custom::Highlight => Format::Highlight(Some(OTHER)),
                    Custom::Letters => Format::LetterSpacing(Some(OTHER)),
                    Custom::Lines => Format::LineSpacing(Some(OTHER)),
                }),
                _ => false,
            };
            Item::Entry { label, keys, command: *command, checked }
        };
        let mut items: Vec<Item> =
            GROUPS[group].menu.iter().map(|c| c.as_ref().map_or(Item::Line, entry)).collect();
        if group == SPACING {
            let second = items.iter().position(|i| matches!(i, Item::Line)).map_or(0, |i| i + 1);
            items.insert(second, Item::Heading("Lines"));
            items.insert(0, Item::Heading("Letters"));
        }
        items
    }

    /// The name of the button under the mouse, just below it.
    pub(super) fn draw_tip(&mut self, painter: &mut Painter) {
        if self.menu.is_some() {
            return;
        }
        let (name, keys) = match self.hover {
            Some(Target::Tool(command)) => self.name_of(command).unwrap_or_default(),
            Some(Target::Menu(which)) if (MENUS.len()..MENUS.len() + GROUPS.len()).contains(&which) => {
                (GROUPS[which - MENUS.len()].name.to_owned(), "")
            }
            _ => return,
        };
        // Buttons that say what they do need no name.
        if name.is_empty() {
            return;
        }
        let area = self.hot.iter().rfind(|(_, t)| Some(*t) == self.hover).map(|(r, _)| *r);
        let Some(area) = area else { return };
        let theme = self.ui.theme;
        let name = self.ui.label(&name, TEXT, theme.text);
        let keys = self.ui.label(keys, TEXT, theme.muted);
        let (pad, space) = (self.px(8.0), if keys.width() > 0.0 { self.px(12.0) } else { 0.0 });
        let w = (name.width() + space + keys.width() + 2.0 * pad).ceil();
        let x = area.x.min(self.width - w - self.px(6.0)).max(self.px(6.0));
        let tip = Rect { x, y: area.y + area.h + self.px(6.0), w, h: self.px(26.0) };
        let thick = self.px(1.0);
        painter.shadow(tip, self.px(5.0));
        let (x, y) = (tip.x - thick, tip.y - thick);
        let outer = Rect { x, y, w: tip.w + 2.0 * thick, h: tip.h + 2.0 * thick };
        painter.rounded(outer, self.px(5.0), theme.border);
        painter.rounded(tip, self.px(4.0), theme.background);
        let at = |h: f32| (tip.y + (tip.h - h) / 2.0).round();
        painter.text(&name, tip.x + pad, at(name.height()), theme.text);
        let x = tip.x + pad + name.width() + space;
        painter.text(&keys, x, at(keys.height()), theme.muted);
    }
}

fn icon(command: Command) -> &'static str {
    match command {
        Command::Picture => icons::PICTURE,
        Command::AddComment => icons::COMMENT,
        Command::Format(format) => match format {
            Format::Bold => icons::BOLD,
            Format::Italic => icons::ITALIC,
            Format::Strike => icons::STRIKE,
            Format::Heading(level) => icons::HEADINGS[usize::from(level.clamp(1, 6)) - 1],
            Format::Bullets => icons::BULLETS,
            Format::Numbers => icons::NUMBERS,
            Format::Tasks => icons::TASKS,
            Format::Quote => icons::QUOTE,
            Format::Code | Format::CodeBlock => icons::CODE,
            Format::Divider => icons::DIVIDER,
            Format::Link => icons::LINK,
            Format::Table => icons::TABLE,
            Format::Row => icons::ROWS,
            Format::Column => icons::COLUMNS,
            // Only in menus, where there are no icons.
            _ => "",
        },
        _ => "",
    }
}
