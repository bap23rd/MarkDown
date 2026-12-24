//! Everything around the page: menus, tabs, the find bar and the status bar.
//!
//! Like the editor, this knows nothing about the window. Whatever needs the
//! system (dialogs, the clipboard) is handed back as a [`Command`].

mod agent;
mod checklist;
mod comments;
mod connect;
mod icons;
mod online;
mod panes;
mod pictures;
mod popups;
mod toolbar;
mod unknown;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use winit::keyboard::{Key, ModifiersState, NamedKey};

use markdown_core::export::{self, Flavor};
use markdown_core::parse::Side;
use markdown_core::tags;

use crate::assets::{self, Home};
use crate::card::Choice;
use crate::checklist::Checklist;
use crate::comments::{self as threads, Comments};
use crate::connect::{Agent, Places};
use crate::editor::{
    COLOURS, Editor, Format, HIGHLIGHTS, Heading, LETTER_SPACINGS, LINE_SPACINGS, Mark, Move,
};
use crate::field::Field;
use crate::file::File;
use crate::find;
use crate::images::{Access, Images};
use crate::layout::{Engine, Rect};
use crate::paint::{Painter, scroll_thumb};
use crate::settings::{Online, Settings};
use crate::theme::{self, Color, Theme};

pub use agent::AGENT;
pub use checklist::Half;
pub use panes::View;
pub use popups::Custom;

/// The right-click menu, numbered after all the others.
const CONTEXT: usize = usize::MAX;
/// The rules for online pictures, from the box in place of one.
const ONLINE: usize = usize::MAX - 1;

const MENU_HEIGHT: f32 = 30.0;
const TABS_HEIGHT: f32 = 34.0;
const FIND_HEIGHT: f32 = 42.0;
const STATUS_HEIGHT: f32 = 26.0;
const OUTLINE_WIDTH: f32 = 230.0;
const OUTLINE_ROW: f32 = 26.0;
const TEXT: f32 = 12.5;
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

const MENUS: [&str; 4] = ["File", "Edit", "Format", "View"];
/// Letters that open them with Alt.
const MENU_KEYS: [&str; 4] = ["f", "e", "o", "v"];
const FORMAT_MENU: usize = 2;
const VIEWS: [(&str, View); 3] =
    [("Live", View::Live), ("Source", View::Source), ("Split", View::Split)];

/// Something the user can ask for, from a menu or the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    Open,
    OpenRecent(usize),
    ClearRecent,
    Save,
    SaveAs,
    CloseTab(usize),
    CloseActiveTab,
    Undo,
    Redo,
    Cut,
    Copy,
    /// Copy as it is written, styling characters and all.
    CopySource,
    Paste,
    /// Change where the link at the cursor goes.
    EditLink,
    /// Type a value the menus do not list.
    Custom(Custom),
    SelectAll,
    Format(Format),
    /// Choose a picture to add.
    Picture,
    /// Write a comment about the selection.
    AddComment,
    /// Show or hide the panel of comments.
    Comments,
    /// Show or hide the checklist.
    Checklist,
    /// Let agents on this computer work with the open documents, or stop.
    Agents,
    /// When to load pictures from the web or another computer.
    Online(Online),
    UndoAgent,
    /// The box for setting agents up.
    ConnectAgents,
    /// Save the skill to a file, or copy the settings, for any agent.
    SaveSkill,
    CopySetup,
    /// Save a plain Markdown copy.
    Export(Flavor),
    /// Copy as plain Markdown.
    CopyPlain(Flavor),
    Find,
    Replace,
    /// Switch between source and page.
    Source,
    Split,
    /// Work in the other half of the split view.
    OtherPane,
    Toolbar,
    Outline,
    Dark,
    NextTab,
    PreviousTab,
}

/// What came of some input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignored,
    /// Handled; the window needs drawing.
    Done,
    /// Only the window can do this one.
    Ask(Command),
}

/// Something under the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// One of the menus, or past those, a toolbar dropdown.
    Menu(usize),
    Item(usize),
    Tab(usize),
    CloseTab(usize),
    NewTab,
    FindField,
    ReplaceField,
    PopupField,
    CommentField,
    /// The panel of comments, between the cards.
    Comments,
    Card(u32),
    PostComment,
    CancelComment,
    Resolve(u32),
    DeleteThread(u32),
    ShowResolved,
    CloseComments,
    /// Turn the side panel to its other half.
    Side(Half),
    TickItem(u32),
    EditItem(u32),
    RemoveItem(u32),
    PutItemBack,
    ItemField,
    /// The button that sends what is in the box.
    SendItem,
    EnableMcp(Agent),
    InstallSkill(Agent),
    /// Save the skill, from an agent's row or from the foot of the box.
    SaveSkill(Option<Agent>),
    AgentInfo(Agent),
    CloseConnect,
    /// A button on the box for an online picture, by its place among them.
    Online(Choice, usize),
    /// What to do about files that are not recognised.
    RemoveFiles,
    KeepFiles,
    CloseFiles,
    PreviousMatch,
    NextMatch,
    MatchCase,
    ReplaceOne,
    ReplaceAll,
    CloseFind,
    Tool(Command),
    View(View),
    Heading(usize),
    /// The outline, between headings.
    Outline,
    /// The corner of a picture.
    Resize,
    /// Buttons on a picture.
    Wrap(Option<Side>),
    FullSize,
    /// Interface that does nothing, but is not the page either.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Page,
    Find,
    Replace,
    Popup,
    Comment,
    Checklist,
}

enum Item {
    Line,
    Heading(&'static str),
    Entry { label: String, keys: &'static str, command: Command, checked: bool },
}

struct OpenMenu {
    which: usize,
    /// Highlighted with the arrow keys or mouse.
    item: Option<usize>,
}

pub struct Tab {
    /// Stays the same while the tab is open, for agents to name it by.
    pub id: u64,
    pub editor: Editor,
    pub file: File,
    other: Option<panes::Other>,
    words: (u64, usize),
    outline: Outline,
    pub comments: Comments,
    pub checklist: Checklist,
    /// Set for a tab an agent made to draft in: the revision it left, so
    /// that anyone else's change shows.
    draft: Option<u64>,
    /// The marks in the text, and the revision they were read from.
    marks: (Option<u64>, Vec<Mark>),
    /// What it may load from elsewhere.
    access: Access,
    /// Its unrecognised files may stay.
    keeps_unknown: bool,
    /// Files were taken out of it, which saving makes final.
    trimmed: bool,
}

#[derive(Default)]
struct Outline {
    headings: Vec<Heading>,
    /// What the headings were read from: revision, and whether as source.
    made_for: Option<(u64, bool)>,
    scroll: f32,
    /// The heading the cursor was under, to notice when that changes.
    current: Option<usize>,
}

struct Find {
    query: Field,
    replacement: Field,
    match_case: bool,
    /// Where searching starts while the query is being typed.
    from: usize,
    /// What the highlights were made for: tab, revision, query, case.
    made_for: Option<(usize, u64, String, bool)>,
    message: Option<String>,
}

pub struct Shell {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub settings: Settings,
    ui: Engine,
    wake: Arc<dyn Fn() + Send + Sync>,
    width: f32,
    height: f32,
    menu: Option<OpenMenu>,
    find: Option<Find>,
    focus: Focus,
    /// Clickable areas as last drawn, topmost last.
    hot: Vec<(Rect, Target)>,
    hover: Option<Target>,
    field_caret: Option<Rect>,
    mouse: (f32, f32),
    clicks: u8,
    last_click: Option<Instant>,
    /// Where in the scroll bar's thumb it was grabbed.
    scroll_grab: Option<f32>,
    /// A wide table's scroll bar being dragged.
    pan_grab: Option<(usize, f32)>,
    panel: comments::Panel,
    list: checklist::List,
    connect: Option<connect::Connect>,
    /// Where agents keep their settings; `None` in most tests.
    pub agent_places: Option<Places>,
    /// Where the picture with controls on it starts.
    picture: Option<usize>,
    resize: Option<pictures::Resize>,
    popup: Option<popups::Popup>,
    /// Where the right-click menu was asked for.
    context: (f32, f32),
    /// Where the link under the mouse goes.
    link_tip: Option<String>,
    /// The addresses of the online pictures asking to be loaded, as drawn.
    asking: Vec<String>,
    /// When one of those was last answered.
    answered: Option<Instant>,
    /// How far the list of unrecognised files is scrolled.
    files_scroll: f32,
    /// What was last copied as seen, and as written, so that pasting it here
    /// keeps its styling.
    copied: Option<(String, String)>,
}

impl Shell {
    pub fn new(scale: f32, settings: Settings, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let mut ui = Engine::new(scale);
        ui.theme = theme_for(&settings);
        let mut shell = Self {
            tabs: vec![],
            active: 0,
            settings,
            ui,
            wake,
            width: 800.0,
            height: 600.0,
            menu: None,
            find: None,
            focus: Focus::Page,
            hot: vec![],
            hover: None,
            field_caret: None,
            mouse: (-1.0, -1.0),
            clicks: 0,
            last_click: None,
            scroll_grab: None,
            pan_grab: None,
            panel: comments::Panel::default(),
            list: checklist::List::default(),
            connect: None,
            agent_places: None,
            picture: None,
            resize: None,
            popup: None,
            context: (0.0, 0.0),
            link_tip: None,
            asking: vec![],
            answered: None,
            files_scroll: 0.0,
            copied: None,
        };
        shell.add_tab(String::new(), File::default());
        shell
    }

    // ---- Tabs --------------------------------------------------------------

    pub fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub fn editor(&mut self) -> &mut Editor {
        &mut self.tabs[self.active].editor
    }

    fn add_tab(&mut self, text: String, file: File) {
        let mut images = Images::new(self.wake.clone());
        images.set_folder(file.folder());
        images.set_barred(file.barred());
        let access = Access { rule: self.settings.online, ..Access::default() };
        images.set_access(access.clone());
        let editor = Editor::new(text, self.ui.another(), images);
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let tab = Tab {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            editor,
            file,
            other: None,
            words: (u64::MAX, 0),
            outline: Outline::default(),
            comments: Comments::default(),
            checklist: Checklist::default(),
            draft: None,
            marks: (None, vec![]),
            access,
            keeps_unknown: false,
            trimmed: false,
        };
        // An untouched blank tab is only a placeholder.
        let placeholder = self.tabs.get(self.active).is_some_and(|t| {
            t.file.path.is_none() && t.editor.text().is_empty() && !t.is_dirty()
        });
        if placeholder && tab.file.path.is_some() {
            self.tabs[self.active] = tab;
        } else {
            let at = (self.active + 1).min(self.tabs.len());
            self.tabs.insert(at, tab);
            self.active = at;
        }
        self.arrange();
    }

    /// Show a file, in the tab that already has it if there is one.
    pub fn open(&mut self, path: &Path) -> std::io::Result<()> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let same = |t: &Tab| t.file.path.as_ref().is_some_and(|p| same_path(p, &path));
        if let Some(open) = self.tabs.iter().position(same) {
            self.show_tab(open);
            return Ok(());
        }
        match File::open(&path) {
            Ok((file, text)) => {
                let package = file.package_folder().map(Path::to_owned);
                self.add_tab(text, file);
                if let Some(folder) = package {
                    let tab = self.tab();
                    let marked = tab.editor.comment_ids();
                    tab.comments = Comments::load(&folder, &marked);
                    tab.checklist = Checklist::load(&folder);
                    // Comments waiting to be read are worth showing.
                    let waiting = tab.comments.threads.iter();
                    let commented = waiting.filter(|t| marked.contains(&t.id)).any(|t| !t.resolved);
                    let (done, total) = self.tab().checklist.progress();
                    if commented || done < total {
                        self.show_side(if commented { Half::Comments } else { Half::Checklist });
                        self.open_panel(true);
                    }
                }
                self.focus = Focus::Page;
                self.settings.remember(&path);
                Ok(())
            }
            Err(error) => {
                self.settings.forget(&path);
                Err(error)
            }
        }
    }

    /// Would saving to `path` wipe out what something else wrote there since
    /// the active document was opened or saved?
    pub fn overwrites_changes(&mut self, path: &Path) -> bool {
        let file = &self.tab().file;
        file.path.as_deref().is_some_and(|own| same_path(own, path)) && file.changed_on_disk()
    }

    /// Write the active document to `path`, which becomes its file.
    pub fn save(&mut self, path: PathBuf) -> std::io::Result<()> {
        let holding = self.settings.holding_folder();
        let tab = self.tab();
        let old = tab.file.path.as_deref();
        let moves = old.is_none_or(|old| !same_path(old, &path));
        let mut file = if moves { tab.file.moved_to(&path)? } else { tab.file.clone() };
        file.path = Some(path.clone());
        // A package takes in every picture it can, however its link was written.
        let edits = if moves || file.package_folder().is_some() {
            let (from, to) = (tab.file.home(&holding), file.home(&holding));
            assets::bring_along(tab.editor.text(), &from, &to, &holding)?
        } else {
            vec![]
        };
        let amended = !edits.is_empty();
        if amended {
            tab.editor.amend(edits);
        }
        let marked = tab.editor.comment_ids();
        let written = match file.package_folder() {
            Some(folder) => tab
                .comments
                .write(folder, &marked)
                .and_then(|()| tab.checklist.write(folder))
                .map(|()| None),
            // Plain Markdown has nowhere to keep them, so their marks go too.
            None => Ok(Some(threads::strip(tab.editor.text(), |id| !tab.comments.has(id)))),
        };
        let saved = written.and_then(|text| file.save(text.as_deref().unwrap_or(tab.editor.text())));
        if let Err(error) = saved {
            if amended {
                tab.editor.undo();
            }
            return Err(error);
        }
        tab.editor.doc.mark_saved();
        tab.comments.unsaved = false;
        tab.checklist.unsaved = false;
        tab.trimmed = false;
        tab.file = file;
        if moves {
            let folder = tab.file.folder().map(Path::to_owned);
            for editor in tab.editors() {
                editor.images.set_folder(folder.as_deref());
                editor.forget_layouts();
            }
        }
        self.settings.remember(&path);
        Ok(())
    }

    /// Write a plain Markdown copy of the active document to `path`.
    pub fn export(&mut self, path: PathBuf, flavor: Flavor) -> std::io::Result<()> {
        let holding = self.settings.holding_folder();
        let tab = self.tab();
        if tab.file.path.as_ref().is_some_and(|own| same_path(own, &path)) {
            let advice = "Choose another name, so that the original keeps its formatting.";
            return Err(std::io::Error::other(advice));
        }
        let (from, to) = (tab.file.home(&holding), Home::beside(&path));
        let text = assets::export(tab.editor.text(), flavor, &from, &to, &holding)?;
        crate::file::write(&path, &tab.file.encode(&text))
    }

    /// The selection, or the whole document, as plain Markdown.
    pub fn plain_copy(&mut self, flavor: Flavor) -> String {
        let editor = self.editor();
        let text = editor.text();
        let mut range = editor.source_selection();
        if range.is_empty() {
            range = 0..text.len();
        }
        let edits = export::plain(text, flavor, &mut |_, _| None);
        export::render(text, range, &edits)
    }

    /// Add a picture at the cursor of the active document.
    pub fn add_picture(&mut self, source: assets::Source) -> std::io::Result<()> {
        let holding = self.settings.holding_folder();
        let tab = self.tab();
        let markdown = assets::add(source, &tab.file.home(&holding))?;
        tab.editor.insert_picture(&markdown);
        self.focus = Focus::Page;
        Ok(())
    }

    /// Move the cursor to where something was dropped.
    pub fn drop_at(&mut self, x: f32, y: f32) {
        self.reach(x, y);
        let page = self.page();
        if page.contains(x, y) {
            self.editor().place(x - page.x, y - page.y);
        }
    }

    /// Make the pane under a point the one being worked in.
    fn reach(&mut self, x: f32, y: f32) {
        if self.other_page().is_some_and(|page| page.contains(x, y)) {
            self.switch_pane();
        }
    }

    /// Does typing go into the document, rather than a box?
    pub fn on_page(&self) -> bool {
        self.focus == Focus::Page
    }

    pub fn show_tab(&mut self, i: usize) {
        self.active = i.min(self.tabs.len() - 1);
        self.editor().dragging = false;
        (self.picture, self.resize) = (None, None);
        (self.popup, self.link_tip) = (None, None);
        if self.focus == Focus::Popup {
            self.focus = Focus::Page;
        }
        if let Some(find) = &mut self.find {
            find.from = 0;
            find.message = None;
        }
        self.arrange();
    }

    /// Close without asking: the caller has checked for unsaved work.
    pub fn close_tab(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.active = 0;
            self.add_tab(String::new(), File::default());
        }
        let active = if i < self.active { self.active - 1 } else { self.active };
        self.show_tab(active.min(self.tabs.len() - 1));
    }

    fn step_tab(&mut self, by: isize) {
        let count = self.tabs.len() as isize;
        self.show_tab((self.active as isize + by).rem_euclid(count) as usize);
    }

    // ---- Layout ------------------------------------------------------------

    pub fn resize(&mut self, width: f32, height: f32) {
        (self.width, self.height) = (width, height);
        self.arrange();
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.ui.scale = scale;
        for tab in &mut self.tabs {
            tab.editors().for_each(|editor| editor.set_scale(scale));
        }
        self.arrange();
    }

    fn px(&self, value: f32) -> f32 {
        (value * self.ui.scale).round()
    }

    fn toolbar_top(&self) -> f32 {
        self.px(MENU_HEIGHT)
    }

    fn tabs_top(&self) -> f32 {
        let toolbar = if self.settings.toolbar { self.px(toolbar::HEIGHT) } else { 0.0 };
        self.toolbar_top() + toolbar
    }

    fn find_top(&self) -> f32 {
        self.tabs_top() + self.px(TABS_HEIGHT)
    }

    // ---- Commands ----------------------------------------------------------

    pub fn run(&mut self, command: Command) -> Outcome {
        self.menu = None;
        match command {
            Command::New => {
                self.add_tab(String::new(), File::default());
                self.focus = Focus::Page;
            }
            Command::ClearRecent => self.settings.clear_recent(),
            Command::CloseActiveTab => return Outcome::Ask(Command::CloseTab(self.active)),
            Command::Undo if self.focus == Focus::Page => self.editor().undo(),
            Command::Redo if self.focus == Focus::Page => self.editor().redo(),
            Command::Undo | Command::Redo => {}
            Command::SelectAll => match self.field() {
                Some(field) => field.select_all(),
                None => self.editor().select_all(),
            },
            Command::Format(format) => {
                self.focus = Focus::Page;
                self.editor().format(format);
                // The address does not show on the page, so ask for it.
                if format == Format::Link && !self.editor().engine.source_mode {
                    self.edit_link();
                }
            }
            Command::EditLink => self.edit_link(),
            Command::AddComment => self.add_comment(),
            Command::Comments => self.toggle_side(Half::Comments),
            Command::Checklist => self.toggle_side(Half::Checklist),
            Command::Agents => {
                self.settings.agents = !self.settings.agents;
                self.settings.save();
            }
            Command::UndoAgent if self.focus == Focus::Page => self.editor().undo_by(AGENT),
            Command::UndoAgent => {}
            Command::ConnectAgents => self.open_connect(),
            Command::Custom(custom) => self.custom(custom),
            Command::Find => self.open_find(Focus::Find),
            Command::Replace => self.open_find(Focus::Replace),
            Command::Source => {
                let source = self.tab().view() == View::Source;
                self.set_view(if source { View::Live } else { View::Source });
            }
            Command::Split => {
                let pane =
                    if self.editor().engine.source_mode { View::Source } else { View::Live };
                let split = self.tab().view() == View::Split;
                self.set_view(if split { pane } else { View::Split });
            }
            Command::OtherPane => self.switch_pane(),
            Command::Toolbar => {
                self.settings.toolbar = !self.settings.toolbar;
                self.settings.save();
                self.arrange();
            }
            Command::Online(rule) => self.set_online(rule),
            Command::Outline => {
                self.settings.outline = !self.settings.outline;
                self.settings.save();
                self.arrange();
            }
            Command::Dark => {
                self.settings.dark = !self.settings.dark;
                let theme = theme_for(&self.settings);
                self.ui.theme = theme;
                for tab in &mut self.tabs {
                    for editor in tab.editors() {
                        editor.engine.theme = theme;
                        editor.forget_layouts();
                    }
                }
                self.settings.save();
            }
            Command::NextTab => self.step_tab(1),
            Command::PreviousTab => self.step_tab(-1),
            Command::Open
            | Command::OpenRecent(_)
            | Command::Save
            | Command::SaveAs
            | Command::CloseTab(_)
            | Command::Cut
            | Command::Copy
            | Command::CopySource
            | Command::Paste
            | Command::Picture
            | Command::SaveSkill
            | Command::CopySetup
            | Command::Export(_)
            | Command::CopyPlain(_) => return Outcome::Ask(command),
        }
        Outcome::Done
    }

    fn shortcut(c: &str, shift: bool) -> Option<Command> {
        Some(match (c.to_lowercase().as_str(), shift) {
            ("n", false) => Command::New,
            ("o", false) => Command::Open,
            ("s", false) => Command::Save,
            ("s", true) => Command::SaveAs,
            ("w", false) => Command::CloseActiveTab,
            ("z", false) => Command::Undo,
            ("y", false) | ("z", true) => Command::Redo,
            ("x", false) => Command::Cut,
            ("c", false) => Command::Copy,
            ("v", _) => Command::Paste,
            ("a", false) => Command::SelectAll,
            ("b", false) => Command::Format(Format::Bold),
            ("u", false) => Command::Format(Format::Underline),
            ("i", false) => Command::Format(Format::Italic),
            ("x", true) => Command::Format(Format::Strike),
            ("e", false) => Command::Format(Format::Code),
            ("0", false) => Command::Format(Format::Heading(0)),
            ("1", false) => Command::Format(Format::Heading(1)),
            ("2", false) => Command::Format(Format::Heading(2)),
            ("3", false) => Command::Format(Format::Heading(3)),
            ("u", true) => Command::Format(Format::Bullets),
            ("o", true) => Command::Format(Format::Numbers),
            ("t", true) => Command::Format(Format::Tasks),
            ("q", true) => Command::Format(Format::Quote),
            ("k", true) => Command::Format(Format::CodeBlock),
            ("k", false) => Command::Format(Format::Link),
            ("m", false) => Command::AddComment,
            ("c", true) => Command::Comments,
            ("p", true) => Command::Checklist,
            ("t", false) => Command::Format(Format::Table),
            ("f", false) => Command::Find,
            ("h", false) => Command::Replace,
            ("l", true) => Command::Dark,
            ("e", true) => Command::Outline,
            ("/", _) => Command::Source,
            ("\\", _) => Command::Split,
            _ => return None,
        })
    }

    fn items(&self, menu: usize) -> Vec<Item> {
        let entry = |label: &str, keys, command| Item::Entry {
            label: label.to_owned(),
            keys,
            command,
            checked: false,
        };
        let toggle = |label: &str, keys, command, checked| Item::Entry {
            label: label.to_owned(),
            keys,
            command,
            checked,
        };
        match menu {
            0 => {
                let mut items = vec![
                    entry("New", "Ctrl+N", Command::New),
                    entry("Open…", "Ctrl+O", Command::Open),
                    Item::Line,
                    entry("Save", "Ctrl+S", Command::Save),
                    entry("Save As…", "Ctrl+Shift+S", Command::SaveAs),
                    Item::Line,
                    entry("Export as Clean Markdown…", "", Command::Export(Flavor::Clean)),
                    entry("Export as Compatible Markdown…", "", Command::Export(Flavor::Compatible)),
                    Item::Line,
                ];
                if !self.settings.recent.is_empty() {
                    items.push(Item::Heading("Recent"));
                    for (i, path) in self.settings.recent.iter().enumerate() {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        items.push(entry(&name, "", Command::OpenRecent(i)));
                    }
                    items.push(entry("Clear Recent Files", "", Command::ClearRecent));
                    items.push(Item::Line);
                }
                items.push(entry("Close Tab", "Ctrl+W", Command::CloseActiveTab));
                items
            }
            1 => vec![
                entry("Undo", "Ctrl+Z", Command::Undo),
                entry("Redo", "Ctrl+Y", Command::Redo),
                entry("Undo Agent's Change", "", Command::UndoAgent),
                Item::Line,
                entry("Cut", "Ctrl+X", Command::Cut),
                entry("Copy", "Ctrl+C", Command::Copy),
                entry("Copy Source", "", Command::CopySource),
                entry("Paste", "Ctrl+V", Command::Paste),
                entry("Copy as Clean Markdown", "", Command::CopyPlain(Flavor::Clean)),
                entry("Copy as Compatible Markdown", "", Command::CopyPlain(Flavor::Compatible)),
                entry("Select All", "Ctrl+A", Command::SelectAll),
                Item::Line,
                entry("Find…", "Ctrl+F", Command::Find),
                entry("Replace…", "Ctrl+H", Command::Replace),
            ],
            FORMAT_MENU => {
                let on = self.tabs[self.active].editor.formats();
                let format = |label: &str, keys, format| {
                    toggle(label, keys, Command::Format(format), on.contains(&format))
                };
                let mut items = vec![
                    format("Bold", "Ctrl+B", Format::Bold),
                    format("Italic", "Ctrl+I", Format::Italic),
                    format("Strikethrough", "Ctrl+Shift+X", Format::Strike),
                    format("Underline", "Ctrl+U", Format::Underline),
                    format("Code", "Ctrl+E", Format::Code),
                    Item::Line,
                    format("Heading 1", "Ctrl+1", Format::Heading(1)),
                    format("Heading 2", "Ctrl+2", Format::Heading(2)),
                    format("Heading 3", "Ctrl+3", Format::Heading(3)),
                    format("Plain Text", "Ctrl+0", Format::Heading(0)),
                    Item::Line,
                    format("Bulleted List", "Ctrl+Shift+U", Format::Bullets),
                    format("Numbered List", "Ctrl+Shift+O", Format::Numbers),
                    format("Task List", "Ctrl+Shift+T", Format::Tasks),
                    format("Quote", "Ctrl+Shift+Q", Format::Quote),
                    format("Code Block", "Ctrl+Shift+K", Format::CodeBlock),
                    Item::Line,
                    entry("Link", "Ctrl+K", Command::Format(Format::Link)),
                    entry("Picture…", "", Command::Picture),
                    entry("Divider", "", Command::Format(Format::Divider)),
                    entry("Table", "Ctrl+T", Command::Format(Format::Table)),
                    entry("Comment", "Ctrl+M", Command::AddComment),
                ];
                if on.contains(&Format::Row) {
                    items.push(entry("Add Row Below", "", Command::Format(Format::Row)));
                    items.push(entry("Add Column Right", "", Command::Format(Format::Column)));
                }
                items
            }
            CONTEXT => {
                let mut items = vec![
                    entry("Cut", "Ctrl+X", Command::Cut),
                    entry("Copy", "Ctrl+C", Command::Copy),
                    entry("Copy as Plain Markdown", "", Command::CopyPlain(Flavor::Clean)),
                    entry("Copy Source", "", Command::CopySource),
                    Item::Line,
                    entry("Paste", "Ctrl+V", Command::Paste),
                ];
                if self.tabs[self.active].editor.commentable().is_some() {
                    items.push(Item::Line);
                    items.push(entry("Comment", "Ctrl+M", Command::AddComment));
                }
                if self.tabs[self.active].editor.link_address().is_some() {
                    items.push(Item::Line);
                    items.push(entry("Edit Link…", "", Command::EditLink));
                }
                items
            }
            ONLINE => {
                let mut items = vec![Item::Heading("Online pictures, from now on")];
                items.extend(self.online_items());
                items
            }
            dropdown if dropdown >= MENUS.len() => self.dropdown(dropdown - MENUS.len()),
            _ => {
                let view = self.tabs[self.active].view();
                let mut items = vec![
                    toggle("Source View", "Ctrl+/", Command::Source, view == View::Source),
                    toggle("Split View", "Ctrl+\\", Command::Split, view == View::Split),
                    Item::Line,
                    toggle("Toolbar", "", Command::Toolbar, self.settings.toolbar),
                    toggle("Outline", "Ctrl+Shift+E", Command::Outline, self.settings.outline),
                    toggle("Dark Mode", "Ctrl+Shift+L", Command::Dark, self.settings.dark),
                    toggle(
                        "Comments",
                        "Ctrl+Shift+C",
                        Command::Comments,
                        self.panel.open && self.panel.side == Half::Comments,
                    ),
                    toggle(
                        "Checklist",
                        "Ctrl+Shift+P",
                        Command::Checklist,
                        self.panel.open && self.panel.side == Half::Checklist,
                    ),
                    toggle("Allow Agents", "", Command::Agents, self.settings.agents),
                    entry("Connect an Agent…", "", Command::ConnectAgents),
                    Item::Line,
                    Item::Heading("Online Pictures"),
                ];
                items.extend(self.online_items());
                items.extend([
                    Item::Line,
                    entry("Next Tab", "Ctrl+Tab", Command::NextTab),
                    entry("Previous Tab", "Ctrl+Shift+Tab", Command::PreviousTab),
                ]);
                items
            }
        }
    }

    fn online_items(&self) -> impl Iterator<Item = Item> + use<> {
        let now = self.settings.online;
        Online::ALL.into_iter().map(move |(rule, name)| Item::Entry {
            label: name.to_owned(),
            keys: "",
            command: Command::Online(rule),
            checked: rule == now,
        })
    }

    /// What the open menu offers, by item; `None` for lines and headings.
    pub fn menu_commands(&self) -> Vec<Option<Command>> {
        let items = self.menu.as_ref().map(|m| self.items(m.which)).unwrap_or_default();
        let command = |item| match item {
            Item::Entry { command, .. } => Some(command),
            _ => None,
        };
        items.into_iter().map(command).collect()
    }

    /// Name and keys of a formatting command, for its button.
    fn name_of(&self, command: Command) -> Option<(String, &'static str)> {
        let plain = |label: &str| Some((label.to_owned(), ""));
        let named = |value: Option<&str>, list: &[(&str, &str)], none: &str| {
            let found = value.and_then(|v| list.iter().find(|(w, _)| *w == v));
            Some((found.map_or(none, |(_, name)| *name).to_owned(), ""))
        };
        match command {
            Command::Format(Format::Superscript) => return plain("Superscript"),
            Command::Format(Format::Subscript) => return plain("Subscript"),
            Command::Format(Format::LineBreak) => return Some(("Line Break".into(), "Shift+Enter")),
            Command::Format(Format::Dropdown) => return plain("Dropdown Block"),
            Command::Format(Format::Colour(v)) => return named(v, &COLOURS, "No Colour"),
            Command::Format(Format::Highlight(v)) => return named(v, &HIGHLIGHTS, "No Highlight"),
            Command::Format(Format::LetterSpacing(v)) => return named(v, &LETTER_SPACINGS, "Normal"),
            Command::Format(Format::LineSpacing(v)) => return named(v, &LINE_SPACINGS, "Normal"),
            Command::Custom(_) => return plain("Custom…"),
            // Only in the menu while they can be used.
            Command::Format(Format::Row) => return Some(("Add Row Below".into(), "")),
            Command::Format(Format::Column) => return Some(("Add Column Right".into(), "")),
            // Only in the toolbar.
            Command::Format(Format::Heading(level @ 4..)) => {
                return Some((format!("Heading {level}"), ""));
            }
            _ => {}
        }
        self.items(FORMAT_MENU).into_iter().find_map(|item| match item {
            Item::Entry { label, keys, command: c, .. } if c == command => Some((label, keys)),
            _ => None,
        })
    }

    // ---- Find and replace --------------------------------------------------

    fn field(&mut self) -> Option<&mut Field> {
        if self.focus == Focus::Popup {
            return self.popup.as_mut().map(|p| &mut p.field);
        }
        if self.focus == Focus::Comment {
            return Some(&mut self.panel.field);
        }
        if self.focus == Focus::Checklist {
            return Some(&mut self.list.field);
        }
        let find = self.find.as_mut()?;
        match self.focus {
            Focus::Page | Focus::Popup | Focus::Comment | Focus::Checklist => None,
            Focus::Find => Some(&mut find.query),
            Focus::Replace => Some(&mut find.replacement),
        }
    }

    fn open_find(&mut self, focus: Focus) {
        let from = self.editor().selection().start;
        let selected = self.editor().selected_text().to_owned();
        let find = self.find.get_or_insert_with(|| Find {
            query: Field::default(),
            replacement: Field::default(),
            match_case: false,
            from,
            made_for: None,
            message: None,
        });
        find.from = from;
        find.message = None;
        if !selected.is_empty() && !selected.contains('\n') {
            find.query.set(&selected);
        }
        find.query.select_all();
        find.replacement.select_all();
        self.focus = if find.query.text().is_empty() { Focus::Find } else { focus };
        self.arrange();
    }

    fn close_find(&mut self) {
        self.find = None;
        self.focus = Focus::Page;
        for tab in &mut self.tabs {
            tab.editors().for_each(|editor| editor.highlights.clear());
        }
        self.arrange();
    }

    /// Bring the highlighted matches up to date.
    fn update_matches(&mut self) {
        let Some(find) = &mut self.find else { return };
        let tab = &mut self.tabs[self.active];
        let editor = &mut tab.editor;
        let query = find.query.text();
        let current = (self.active, editor.doc.revision(), query.to_owned(), find.match_case);
        if find.made_for.as_ref() != Some(&current) {
            editor.highlights = find::matches(editor.text(), query, find.match_case);
            if let Some(other) = &mut tab.other {
                other.editor.highlights = editor.highlights.clone();
            }
            find.made_for = Some(current);
        }
    }

    /// The query changed: show the first match from where the search began.
    fn search_as_typed(&mut self) {
        self.update_matches();
        let Some(find) = &mut self.find else { return };
        find.message = None;
        let editor = &mut self.tabs[self.active].editor;
        let at = editor.highlights.partition_point(|m| m.start < find.from);
        match editor.highlights.get(at).or(editor.highlights.first()).cloned() {
            Some(found) => editor.select(found.start, found.end),
            None => editor.select(find.from, find.from),
        }
        editor.reveal_cursor();
    }

    fn go_to_match(&mut self, forward: bool) {
        self.update_matches();
        let Some(find) = &mut self.find else { return };
        find.message = None;
        let editor = &mut self.tabs[self.active].editor;
        let selection = editor.selection();
        let found = if forward {
            let past = if selection.is_empty() { selection.start } else { selection.end };
            let at = editor.highlights.partition_point(|m| m.start < past);
            editor.highlights.get(at).or(editor.highlights.first())
        } else {
            let at = editor.highlights.partition_point(|m| m.end <= selection.start);
            at.checked_sub(1).map_or(editor.highlights.last(), |i| editor.highlights.get(i))
        };
        if let Some(found) = found.cloned() {
            editor.select(found.start, found.end);
            editor.reveal_cursor();
            find.from = found.start;
        }
    }

    fn replace_one(&mut self) {
        self.update_matches();
        let Some(find) = &self.find else { return };
        let editor = &mut self.tabs[self.active].editor;
        let selection = editor.selection();
        if editor.highlights.contains(&selection) {
            editor.doc.seal();
            editor.replace(selection, find.replacement.text());
            editor.doc.seal();
        }
        self.go_to_match(true);
    }

    fn replace_all(&mut self) {
        self.update_matches();
        let Some(find) = &mut self.find else { return };
        let editor = &mut self.tabs[self.active].editor;
        let ranges = std::mem::take(&mut editor.highlights);
        find.message = Some(match ranges.len() {
            1 => "1 replaced".into(),
            n => format!("{n} replaced"),
        });
        editor.replace_all(&ranges, find.replacement.text());
        find.made_for = None;
    }

    // ---- Keyboard ----------------------------------------------------------

    /// `text` is what the key types, if anything.
    pub fn key(&mut self, key: &Key, text: Option<&str>, modifiers: ModifiersState) -> Outcome {
        let (ctrl, shift) = (modifiers.control_key(), modifiers.shift_key());
        let alt = modifiers.alt_key();
        // Typing moves things from under the mouse.
        (self.picture, self.link_tip) = (None, None);
        if self.boxed() {
            // The question about files wants an answer.
            if *key == Key::Named(NamedKey::Escape) && !self.asks_about_files() {
                self.close_connect();
                return Outcome::Done;
            }
            return Outcome::Ignored;
        }
        if self.menu.is_some()
            && let Some(outcome) = self.menu_key(key)
        {
            return outcome;
        }
        if self.popup.is_some() {
            match key {
                Key::Named(NamedKey::Enter) => {
                    self.close_popup(true);
                    return Outcome::Done;
                }
                Key::Named(NamedKey::Escape) => {
                    self.close_popup(false);
                    return Outcome::Done;
                }
                _ => {}
            }
        }
        if self.focus == Focus::Checklist {
            match key {
                Key::Named(NamedKey::Enter) => {
                    self.enter_item();
                    return Outcome::Done;
                }
                Key::Named(NamedKey::Escape) => {
                    self.cancel_item();
                    return Outcome::Done;
                }
                _ => {}
            }
        }
        if self.focus == Focus::Comment {
            match key {
                // With Shift, a new line.
                Key::Named(NamedKey::Enter) => {
                    match shift {
                        true => self.panel.field.insert("\n"),
                        false => self.post_comment(),
                    }
                    return Outcome::Done;
                }
                Key::Named(NamedKey::Escape) => {
                    self.cancel_comment();
                    return Outcome::Done;
                }
                _ => {}
            }
        }
        match key {
            // AltGr arrives as Ctrl+Alt and types characters.
            Key::Character(c) if ctrl && !alt => {
                return Self::shortcut(c, shift).map_or(Outcome::Ignored, |c| self.run(c));
            }
            Key::Character(c) if alt && !ctrl => {
                let c = c.to_lowercase();
                let Some(which) = MENU_KEYS.iter().position(|k| *k == c) else {
                    return Outcome::Ignored;
                };
                self.menu = Some(OpenMenu { which, item: None });
                return Outcome::Done;
            }
            Key::Named(NamedKey::Tab) if ctrl => {
                return self.run(if shift { Command::PreviousTab } else { Command::NextTab });
            }
            Key::Named(NamedKey::F6) => return self.run(Command::OtherPane),
            Key::Named(NamedKey::F3) if self.find.is_some() => {
                self.go_to_match(!shift);
                return Outcome::Done;
            }
            Key::Named(NamedKey::Escape) if self.find.is_some() => {
                self.close_find();
                return Outcome::Done;
            }
            _ => {}
        }
        if self.focus != Focus::Page {
            return self.field_key(key, text, ctrl, shift);
        }
        self.page_key(key, text, ctrl, shift)
    }

    fn menu_key(&mut self, key: &Key) -> Option<Outcome> {
        let Key::Named(named) = key else {
            self.menu = None;
            return None;
        };
        let which = self.menu.as_ref()?.which;
        let items = self.items(which);
        let menu = self.menu.as_mut()?;
        let step = |from: Option<usize>, by: isize| {
            let count = items.len() as isize;
            let mut at = from.map_or(if by > 0 { -1 } else { count }, |i| i as isize);
            loop {
                at = (at + by).rem_euclid(count);
                if matches!(items[at as usize], Item::Entry { .. }) {
                    return Some(at as usize);
                }
            }
        };
        match named {
            NamedKey::ArrowDown => menu.item = step(menu.item, 1),
            NamedKey::ArrowUp => menu.item = step(menu.item, -1),
            // Toolbar dropdowns are not in a row with the menus.
            NamedKey::ArrowRight | NamedKey::ArrowLeft if which >= MENUS.len() => {}
            NamedKey::ArrowRight | NamedKey::ArrowLeft => {
                let by = if *named == NamedKey::ArrowRight { 1 } else { MENUS.len() - 1 };
                *menu = OpenMenu { which: (which + by) % MENUS.len(), item: None };
            }
            NamedKey::Enter => {
                if let Some(Item::Entry { command, .. }) = menu.item.map(|i| &items[i]) {
                    return Some(self.run(*command));
                }
            }
            NamedKey::Escape => self.menu = None,
            // Holding Alt to reach a menu must not close it again.
            NamedKey::Alt | NamedKey::Control | NamedKey::Shift => return Some(Outcome::Ignored),
            _ => {
                self.menu = None;
                return None;
            }
        }
        Some(Outcome::Done)
    }

    fn field_key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool) -> Outcome {
        match key {
            Key::Named(NamedKey::Enter) if self.focus == Focus::Find => self.go_to_match(!shift),
            Key::Named(NamedKey::Enter) => self.replace_one(),
            Key::Named(NamedKey::Tab) => {
                let to_replace = self.focus == Focus::Find;
                self.focus = if to_replace { Focus::Replace } else { Focus::Find };
                self.field().unwrap().select_all();
            }
            _ => {
                let Some(field) = self.field() else { return Outcome::Ignored };
                let before = field.text().to_owned();
                if !field.key(key, text, ctrl, shift) {
                    return Outcome::Ignored;
                }
                if field.text() != before && self.focus == Focus::Find {
                    self.search_as_typed();
                }
            }
        }
        Outcome::Done
    }

    fn page_key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool) -> Outcome {
        let editor = self.editor();
        match key {
            Key::Named(named) => match named {
                NamedKey::ArrowLeft if ctrl => editor.go(Move::WordLeft, shift),
                NamedKey::ArrowRight if ctrl => editor.go(Move::WordRight, shift),
                NamedKey::ArrowLeft => editor.go(Move::Left, shift),
                NamedKey::ArrowRight => editor.go(Move::Right, shift),
                NamedKey::ArrowUp => editor.go(Move::Up, shift),
                NamedKey::ArrowDown => editor.go(Move::Down, shift),
                NamedKey::PageUp => editor.go(Move::PageUp, shift),
                NamedKey::PageDown => editor.go(Move::PageDown, shift),
                NamedKey::Home if ctrl => editor.go(Move::DocStart, shift),
                NamedKey::End if ctrl => editor.go(Move::DocEnd, shift),
                NamedKey::Home => editor.go(Move::LineStart, shift),
                NamedKey::End => editor.go(Move::LineEnd, shift),
                NamedKey::Backspace if ctrl => editor.delete(Move::WordLeft),
                NamedKey::Delete if ctrl => editor.delete(Move::WordRight),
                NamedKey::Backspace => editor.delete(Move::Left),
                NamedKey::Delete => editor.delete(Move::Right),
                NamedKey::Enter if shift => editor.line_break(),
                NamedKey::Enter => editor.enter(),
                NamedKey::Tab => editor.tab(shift),
                NamedKey::Space if !ctrl => editor.insert(" "),
                _ => return Outcome::Ignored,
            },
            _ => match text {
                Some(text) if !text.is_empty() && !text.chars().any(char::is_control) => {
                    editor.insert(text)
                }
                _ => return Outcome::Ignored,
            },
        }
        Outcome::Done
    }

    /// Text from an input method, going wherever typing goes.
    pub fn insert(&mut self, text: &str) {
        match self.field() {
            Some(field) => {
                field.insert(text);
                if self.focus == Focus::Find {
                    self.search_as_typed();
                }
            }
            None => self.editor().insert(text),
        }
    }

    pub fn paste(&mut self, text: &str) {
        let written = text.replace("\r\n", "\n");
        // What was copied from here comes back with its styling.
        let own = self.copied.as_ref().filter(|(seen, _)| *seen == written);
        match self.focus {
            Focus::Page => {
                let mut text = own.map_or(written.clone(), |(_, source)| source.clone());
                // A comment moves with what is cut, but is not copied.
                if text.contains("<cm") {
                    let tab = &mut self.tabs[self.active];
                    let marked = tab.editor.comment_ids();
                    text = threads::strip(&text, |id| tab.comments.has(id) && !marked.contains(&id));
                }
                self.editor().paste(&text);
            }
            // Only comments run over several lines.
            Focus::Comment => self.insert(&written),
            _ => self.insert(written.lines().next().unwrap_or("")),
        }
    }

    /// The selection as the page shows it.
    pub fn copied(&mut self) -> String {
        if let Some(field) = self.field() {
            return field.selected().to_owned();
        }
        let editor = self.editor();
        let seen = editor.shown_selection();
        let source = editor.text()[editor.source_selection()].to_owned();
        if !seen.is_empty() {
            self.copied = Some((seen.clone(), source));
        }
        seen
    }

    /// The file of the picture that is selected, and how the text writes it.
    /// `None` when the selection is something else.
    pub fn copied_picture(&mut self) -> Option<(PathBuf, String)> {
        if self.focus != Focus::Page {
            return None;
        }
        let tab = &self.tabs[self.active];
        let (_, image) = tab.editor.selected_picture()?;
        // One that cannot be had is named, but not looked for.
        let path = tab.editor.images.resolve(&image.src).unwrap_or_else(|| {
            Path::new(&image.src).file_name().map(PathBuf::from).unwrap_or_default()
        });
        let written = tab.editor.text()[tab.editor.selection()].trim().to_owned();
        Some((path, written))
    }

    /// The selection as it is written.
    pub fn copied_source(&mut self) -> String {
        if let Some(field) = self.field() {
            return field.selected().to_owned();
        }
        let editor = self.editor();
        editor.text()[editor.source_selection()].to_owned()
    }

    pub fn cut(&mut self) {
        if self.focus != Focus::Page {
            self.insert("");
        } else if !self.editor().selection().is_empty() {
            self.editor().delete(Move::Left);
        }
    }

    // ---- Mouse -------------------------------------------------------------

    pub fn target(&self, x: f32, y: f32) -> Option<Target> {
        self.hot.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, t)| *t)
    }

    /// Is the mouse over something to type in?
    pub fn over_text(&self) -> bool {
        let (x, y) = self.mouse;
        match self.target(x, y) {
            Some(target) => {
                matches!(
                    target,
                    Target::FindField
                        | Target::ReplaceField
                        | Target::PopupField
                        | Target::CommentField
                        | Target::ItemField
                )
            }
            None => {
                let bar = self.px(14.0);
                let over = |page: Rect| page.contains(x, y) && x < page.x + page.w - bar;
                over(self.page()) || self.other_page().is_some_and(over)
            }
        }
    }

    pub fn mouse_down(&mut self, extend: bool) -> Outcome {
        let (x, y) = self.mouse;
        let target = self.target(x, y);
        // A click away from the box leaves it as it was.
        if self.popup.is_some() && !matches!(target, Some(Target::PopupField | Target::Nothing)) {
            self.close_popup(false);
        }
        if let Some(menu) = &self.menu {
            let which = menu.which;
            match target {
                Some(Target::Item(i)) => {
                    return match self.items(which).get(i) {
                        Some(Item::Entry { command, .. }) => self.run(*command),
                        _ => Outcome::Ignored,
                    };
                }
                Some(Target::Menu(m)) if m != which => {}
                // Anywhere else only closes the menu.
                _ => {
                    self.menu = None;
                    return Outcome::Done;
                }
            }
        }
        match target {
            Some(target) => self.press(target, x),
            None => {
                self.reach(x, y);
                if self.page().contains(x, y) {
                    self.press_page(x, y, extend)
                } else {
                    Outcome::Ignored
                }
            }
        }
    }

    fn press(&mut self, target: Target, x: f32) -> Outcome {
        match target {
            Target::Menu(which) => self.menu = Some(OpenMenu { which, item: None }),
            Target::Item(_) | Target::Outline | Target::Nothing | Target::Comments => {
                return Outcome::Ignored;
            }
            Target::CommentField => return self.click_comment_field(x, self.mouse.1),
            Target::Card(id) => self.show_thread(id),
            Target::PostComment => self.post_comment(),
            Target::CancelComment => self.cancel_comment(),
            Target::Resolve(id) => self.resolve_thread(id),
            Target::DeleteThread(id) => self.delete_thread(id),
            Target::ShowResolved => self.toggle_resolved(),
            Target::CloseComments => self.open_panel(false),
            Target::Side(side) => self.show_side(side),
            Target::TickItem(id) => self.tick_item(id),
            Target::EditItem(id) => self.edit_item(id),
            Target::RemoveItem(id) => self.remove_item(id),
            Target::PutItemBack => self.put_item_back(),
            Target::ItemField => self.click_item_field(self.mouse.0, self.mouse.1),
            Target::SendItem => self.enter_item(),
            Target::EnableMcp(agent) => self.enable_mcp(agent),
            Target::InstallSkill(agent) => self.install_skill(agent),
            Target::SaveSkill(_) => return self.run(Command::SaveSkill),
            Target::AgentInfo(_) => {}
            Target::CloseConnect => self.close_connect(),
            Target::Online(choice, i) => self.choose_online(choice, i),
            Target::RemoveFiles => self.remove_unknown(),
            Target::KeepFiles => self.tab().keeps_unknown = true,
            Target::CloseFiles => return Outcome::Ask(Command::CloseTab(self.active)),
            Target::Tool(command) => return self.run(command),
            Target::View(view) => self.set_view(view),
            Target::Heading(i) => {
                let tab = &mut self.tabs[self.active];
                if let Some(heading) = tab.outline.headings.get(i) {
                    tab.editor.jump(heading.at);
                }
                self.focus = Focus::Page;
            }
            Target::Tab(i) => {
                self.show_tab(i);
                self.focus = Focus::Page;
            }
            Target::CloseTab(i) => return Outcome::Ask(Command::CloseTab(i)),
            Target::NewTab => return self.run(Command::New),
            Target::FindField | Target::ReplaceField | Target::PopupField => {
                self.focus = match target {
                    Target::FindField => Focus::Find,
                    Target::ReplaceField => Focus::Replace,
                    _ => Focus::Popup,
                };
                let area = self.hot.iter().find(|(_, t)| *t == target).map(|(r, _)| *r);
                let left = area.map_or(0.0, |r| r.x + self.px(8.0));
                let shown = self.field().unwrap().text().to_owned();
                let color = self.ui.theme.text;
                let layout = self.ui.label(&shown, TEXT, color);
                self.field().unwrap().click(&layout, x - left);
            }
            Target::PreviousMatch => self.go_to_match(false),
            Target::NextMatch => self.go_to_match(true),
            Target::MatchCase => {
                if let Some(find) = &mut self.find {
                    find.match_case = !find.match_case;
                }
                self.search_as_typed();
            }
            Target::ReplaceOne => self.replace_one(),
            Target::ReplaceAll => self.replace_all(),
            Target::CloseFind => self.close_find(),
            Target::Resize => self.start_resize(),
            Target::Wrap(side) => self.wrap_picture(side),
            Target::FullSize => self.picture_full_size(),
        }
        Outcome::Done
    }

    fn press_page(&mut self, x: f32, y: f32, extend: bool) -> Outcome {
        self.focus = Focus::Page;
        let page = self.page();
        let (x, y) = (x - page.x, y - page.y);
        if let Some(thumb) = scroll_thumb(self.editor(), page.w)
            && x >= thumb.x - 4.0
        {
            let inside = y >= thumb.y && y < thumb.y + thumb.h;
            self.scroll_grab = Some(if inside { y - thumb.y } else { thumb.h / 2.0 });
            self.drag_scroll(y);
            return Outcome::Done;
        }
        let editor = self.editor();
        if let Some(grab) = editor.pan_grab(x, y + editor.scroll) {
            self.pan_grab = Some(grab);
            return Outcome::Done;
        }
        let editor = self.editor();
        if let Some((row, area)) = editor.language_at(x, y + editor.scroll) {
            let at = (page.x + area.x, page.y + area.y - editor.scroll);
            let language = editor.language(row);
            self.ask(popups::Asks::Language(row), &language, Some(at));
            return Outcome::Done;
        }
        let editor = self.editor();
        if let Some(row) = editor.triangle_at(x, y + editor.scroll) {
            editor.toggle_fold(row);
            return Outcome::Done;
        }
        let again = self.last_click.is_some_and(|t| t.elapsed() < DOUBLE_CLICK);
        self.clicks = if again { self.clicks % 3 + 1 } else { 1 };
        self.last_click = Some(Instant::now());
        let clicks = self.clicks;
        let editor = self.editor();
        editor.doc.seal();
        match clicks {
            1 => {
                editor.point(x, y, extend);
                editor.dragging = true;
            }
            2 => editor.select_word_at(x, y),
            _ => editor.select_row_at(x, y),
        }
        Outcome::Done
    }

    /// Middle click closes a tab.
    pub fn middle_down(&mut self) -> Outcome {
        match self.target(self.mouse.0, self.mouse.1) {
            Some(Target::Tab(i) | Target::CloseTab(i)) => Outcome::Ask(Command::CloseTab(i)),
            _ => Outcome::Ignored,
        }
    }

    pub fn mouse_moved(&mut self, x: f32, y: f32) -> Outcome {
        // Moving to a new spot is not a double click.
        if (x - self.mouse.0).abs() + (y - self.mouse.1).abs() > 4.0 {
            self.clicks = 0;
        }
        self.mouse = (x, y);
        if let Some(outcome) = self.drag_resize() {
            return outcome;
        }
        let page = self.page();
        if self.scroll_grab.is_some() {
            self.drag_scroll(y - page.y);
            return Outcome::Done;
        }
        if let Some(grab) = self.pan_grab {
            self.editor().pan_drag(grab, x - page.x);
            return Outcome::Done;
        }
        let editor = self.editor();
        if editor.dragging {
            let y = y - page.y;
            editor.pan_towards(x - page.x, y + editor.scroll);
            editor.point(x - page.x, y, true);
            if y < 0.0 || y > page.h {
                editor.scroll_by(if y < 0.0 { y } else { y - page.h });
            }
            return Outcome::Done;
        }
        let hover = self.target(x, y);
        let picture = self.picture_at_mouse(hover);
        let same_picture = std::mem::replace(&mut self.picture, picture) == picture;
        let link = self.link_under_mouse();
        let same_link = link == self.link_tip;
        self.link_tip = link;
        if hover == self.hover && same_picture && same_link {
            return Outcome::Ignored;
        }
        self.hover = hover;
        if let Some(menu) = &mut self.menu {
            match hover {
                Some(Target::Item(i)) => menu.item = Some(i),
                // With one menu open, pointing at another opens it.
                Some(Target::Menu(which)) if which != menu.which => {
                    *menu = OpenMenu { which, item: None }
                }
                _ => menu.item = None,
            }
        }
        Outcome::Done
    }

    pub fn mouse_up(&mut self) -> Outcome {
        (self.scroll_grab, self.pan_grab) = (None, None);
        if self.end_resize() {
            return Outcome::Done;
        }
        if std::mem::take(&mut self.editor().dragging) { Outcome::Done } else { Outcome::Ignored }
    }

    pub fn scroll(&mut self, amount: f32) {
        if self.asks_about_files() {
            self.files_scroll += amount; // Limited when drawn.
            return;
        }
        if self.menu.is_some() || self.boxed() {
            return;
        }
        // What was under the mouse has moved away.
        (self.picture, self.link_tip) = (None, None);
        self.close_popup(false);
        match self.target(self.mouse.0, self.mouse.1) {
            Some(
                Target::Comments
                | Target::Card(_)
                | Target::CommentField
                | Target::PostComment
                | Target::CancelComment
                | Target::Resolve(_)
                | Target::DeleteThread(_)
                | Target::TickItem(_)
                | Target::EditItem(_)
                | Target::RemoveItem(_)
                | Target::PutItemBack
                | Target::ItemField
                | Target::SendItem,
            ) => match self.panel.side {
                Half::Comments => self.panel.scroll = (self.panel.scroll + amount).max(0.0),
                Half::Checklist => self.list.scroll = (self.list.scroll + amount).max(0.0),
            },
            Some(Target::Heading(_) | Target::Outline) => {
                let outline = &mut self.tab().outline;
                outline.scroll += amount; // Limited when drawn.
            }
            _ => {
                let (x, y) = self.mouse;
                let over_other = self.other_page().is_some_and(|page| page.contains(x, y));
                let tab = self.tab();
                match &mut tab.other {
                    Some(other) if over_other => other.editor.scroll_by(amount),
                    _ => tab.editor.scroll_by(amount),
                }
            }
        }
    }

    /// The wheel turned sideways, or with Shift. Scrolls a wide table under
    /// the mouse; false if there is none there.
    pub fn pan(&mut self, amount: f32) -> bool {
        if self.menu.is_some() || self.boxed() {
            return false;
        }
        let (x, y) = self.mouse;
        let page = self.page();
        let over_other = self.other_page().filter(|p| p.contains(x, y));
        let tab = self.tab();
        let (editor, place) = match (&mut tab.other, over_other) {
            (Some(other), Some(place)) => (&mut other.editor, place),
            _ if page.contains(x, y) => (&mut tab.editor, page),
            _ => return false,
        };
        let panned = editor.pan_at(y - place.y + editor.scroll, amount);
        if panned {
            (self.picture, self.link_tip) = (None, None);
        }
        panned
    }

    fn drag_scroll(&mut self, y: f32) {
        let Some(grab) = self.scroll_grab else { return };
        let page = self.page();
        let editor = self.editor();
        if let Some(thumb) = scroll_thumb(editor, page.w) {
            let share = (y - grab) / (page.h - thumb.h).max(1.0);
            let target = share * (editor.content_height() - page.h);
            editor.scroll_by(target - editor.scroll);
        }
    }

    // ---- Drawing -----------------------------------------------------------

    /// Where to draw the blinking cursor, if anywhere.
    pub fn caret(&mut self) -> Option<Rect> {
        if self.menu.is_some() || self.boxed() {
            return None;
        }
        if self.focus != Focus::Page {
            return self.field_caret;
        }
        let page = self.page();
        let w = (1.4 * self.ui.scale).round().max(1.0);
        let editor = self.editor();
        if !editor.selection().is_empty() {
            return None;
        }
        let place = editor.cursor_rect();
        if editor.panned_away(place.x) {
            return None;
        }
        let top = (place.y - editor.scroll).round();
        let (y0, y1) = (top.max(0.0), (top + place.h).min(page.h));
        (y1 > y0).then(|| Rect { x: page.x + place.x.round(), y: page.y + y0, w, h: y1 - y0 })
    }

    pub fn title(&mut self) -> String {
        let tab = self.tab();
        let dirty = if tab.is_dirty() { "• " } else { "" };
        format!("{dirty}{} - MarkDown", tab.file.name())
    }

    /// Draw everything except the blinking cursor, which the window adds so
    /// that a blink does not mean drawing the page again.
    pub fn draw(&mut self, painter: &mut Painter) {
        self.update_matches();
        self.hot.clear();
        let theme = self.ui.theme;
        painter.begin(theme.background);
        for editor in self.tabs[self.active].editors() {
            if editor.images.arrived() {
                editor.forget_layouts();
            }
        }
        self.follow_comments();
        self.draw_pages(painter);
        self.draw_asking(painter);
        self.draw_selected_picture(painter);
        self.draw_picture_controls(painter);
        self.draw_outline(painter, self.document_area());
        self.draw_side(painter);
        self.draw_toolbar(painter);
        self.draw_tabs(painter);
        self.draw_find(painter);
        self.draw_status(painter);
        self.draw_popup(painter);
        self.draw_connect(painter);
        self.draw_menus(painter);
        self.draw_unknown(painter);
        self.draw_tip(painter);
        self.draw_link_tip(painter);
        painter.finish();
    }

    fn label(&mut self, painter: &mut Painter, text: &str, x: f32, area: Rect, muted: bool) -> f32 {
        let theme = self.ui.theme;
        let color = if muted { theme.muted } else { theme.text };
        let layout = self.ui.label(text, TEXT, color);
        painter.text(&layout, x, (area.y + (area.h - layout.height()) / 2.0).round(), color);
        layout.width()
    }

    /// Shorten `text` to fit, ending in an ellipsis.
    fn fit(&mut self, text: &str, width: f32) -> String {
        let color = self.ui.theme.text;
        if self.ui.label(text, TEXT, color).width() <= width {
            return text.to_owned();
        }
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let shorten = |i: usize| format!("{}…", text[..ends[i]].trim_end());
        let (mut low, mut high) = (0, ends.len());
        while low + 1 < high {
            let middle = (low + high) / 2;
            let fits = self.ui.label(&shorten(middle), TEXT, color).width() <= width;
            if fits { low = middle } else { high = middle }
        }
        shorten(low)
    }

    fn draw_menus(&mut self, painter: &mut Painter) {
        let theme = self.ui.theme;
        let bar = Rect { x: 0.0, y: 0.0, w: self.width, h: self.px(MENU_HEIGHT) };
        painter.fill(bar, theme.panel);
        self.hot.push((bar, Target::Nothing));
        let pad = self.px(10.0);
        let mut x = self.px(4.0);
        let open = self.menu.as_ref().map(|m| (m.which, m.item));
        for (i, name) in MENUS.iter().enumerate() {
            let layout = self.ui.label(name, TEXT, theme.text);
            let area = Rect { x, y: self.px(3.0), w: layout.width() + 2.0 * pad, h: bar.h - self.px(6.0) };
            let is_open = open.is_some_and(|(which, _)| which == i);
            if is_open || self.hover == Some(Target::Menu(i)) {
                painter.rounded(area, self.px(4.0), theme.active);
            }
            painter.text(&layout, x + pad, (bar.h - layout.height()) / 2.0, theme.text);
            self.hot.push((area, Target::Menu(i)));
            x += area.w;
        }
        let Some((which, chosen)) = open else { return };
        let button = self.hot.iter().rfind(|(_, t)| *t == Target::Menu(which)).map(|(r, _)| *r);
        let pointer = Rect { x: self.context.0, y: self.context.1, w: 0.0, h: 0.0 };
        let button = button.or((which >= ONLINE).then_some(pointer));
        let Some(button) = button else {
            // The toolbar changed, and the button is gone.
            self.menu = None;
            return;
        };
        let top = button.y + button.h + self.px(3.0);
        let width = self.px(if which < MENUS.len() { 270.0 } else { 230.0 });
        let left = button.x.min(self.width - width - self.px(6.0)).max(0.0);

        let items = self.items(which);
        let (line, edge) = (self.px(9.0), self.px(5.0));
        // Squeeze a long menu into a low window.
        let lines = items.iter().filter(|i| matches!(i, Item::Line)).count();
        // The right-click menu moves up when it would not fit below.
        let tall = (items.len() - lines) as f32 * self.px(27.0) + lines as f32 * line + 2.0 * edge;
        let top = if which >= ONLINE {
            top.min(self.height - tall - edge).max(0.0)
        } else {
            top
        };
        let room = self.height - top - 3.0 * edge - lines as f32 * line;
        let row = self.px(27.0).min((room / (items.len() - lines) as f32).floor());
        let height_of = |item: &Item| if matches!(item, Item::Line) { line } else { row };
        let height = items.iter().map(height_of).sum::<f32>() + 2.0 * edge;
        let area = Rect { x: left, y: top, w: width, h: height };
        let thick = self.px(1.0);
        painter.shadow(area, self.px(8.0));
        let outer = Rect {
            x: area.x - thick,
            y: area.y - thick,
            w: area.w + 2.0 * thick,
            h: area.h + 2.0 * thick,
        };
        painter.rounded(outer, self.px(7.0), theme.border);
        painter.rounded(area, self.px(6.0), theme.background);
        self.hot.push((area, Target::Nothing));

        let mut y = area.y + edge;
        for (i, item) in items.iter().enumerate() {
            let place = Rect { x: area.x + edge, y, w: area.w - 2.0 * edge, h: height_of(item) };
            y += place.h;
            match item {
                Item::Line => {
                    let y = (place.y + place.h / 2.0).round();
                    painter.fill(Rect { y, h: thick, ..place }, theme.border);
                }
                Item::Heading(text) => {
                    self.label(painter, text, place.x + self.px(24.0), place, true);
                }
                Item::Entry { label, keys, checked, command } => {
                    if chosen == Some(i) {
                        painter.rounded(place, self.px(4.0), theme.active);
                    }
                    if *checked {
                        let (x, y) = (place.x + self.px(7.0), place.y + place.h / 2.0);
                        let u = self.ui.scale;
                        let tick = [(x, y), (x + 3.5 * u, y + 3.5 * u), (x + 10.0 * u, y - 4.0 * u)];
                        painter.line(&tick, 1.5 * u, theme.text);
                    }
                    if let Some(color) = self.swatch(*command) {
                        let size = self.px(12.0);
                        let x = place.x + place.w - size - self.px(10.0);
                        let y = (place.y + (place.h - size) / 2.0).round();
                        painter.rounded(Rect { x, y, w: size, h: size }, self.px(3.0), color);
                    }
                    let keys = self.ui.label(keys, TEXT, theme.muted);
                    let right = place.x + place.w - self.px(10.0) - keys.width();
                    let left = place.x + self.px(24.0);
                    let shown = self.fit(label, right - left - self.px(10.0));
                    self.label(painter, &shown, left, place, false);
                    painter.text(&keys, right, place.y + (place.h - keys.height()) / 2.0, theme.muted);
                    self.hot.push((place, Target::Item(i)));
                }
            }
        }
    }

    /// The colour a menu entry stands for, as the page would show it.
    fn swatch(&self, command: Command) -> Option<Color> {
        let theme = self.ui.theme;
        let [r, g, b] = match command {
            Command::Format(Format::Colour(Some(value))) => tags::color(value)?,
            Command::Format(Format::Highlight(Some(value))) => {
                return Some(tags::color(value).map_or(theme.mark, |[r, g, b]| {
                    theme.tint(Color::rgb(r, g, b))
                }));
            }
            _ => return None,
        };
        Some(theme.readable(Color::rgb(r, g, b)))
    }

    fn draw_tabs(&mut self, painter: &mut Painter) {
        let theme = self.ui.theme;
        let u = self.ui.scale;
        let bar = Rect { x: 0.0, y: self.tabs_top(), w: self.width, h: self.px(TABS_HEIGHT) };
        painter.fill(bar, theme.panel);
        painter.fill(Rect { y: bar.y + bar.h - self.px(1.0), h: self.px(1.0), ..bar }, theme.border);
        self.hot.push((bar, Target::Nothing));

        let buttons = self.draw_side_buttons(painter, bar);
        let room = (bar.w - self.px(6.0) - self.px(34.0) - buttons).max(self.px(90.0));
        let count = self.tabs.len() as f32;
        let width = (room / count).clamp(self.px(90.0), self.px(200.0)).floor();
        // When they do not all fit, scroll to keep the active one in view.
        let skip = ((self.active as f32 + 1.0) * width - room).max(0.0);
        let strip = Rect { x: self.px(6.0), w: room, ..bar };
        painter.clip(strip, |painter| {
            for i in 0..self.tabs.len() {
                let x = strip.x + i as f32 * width - skip;
                let area = Rect { x, y: bar.y + self.px(4.0), w: width - self.px(2.0), h: bar.h - self.px(4.0) };
                if area.x + area.w <= strip.x || area.x >= strip.x + strip.w {
                    continue;
                }
                let active = i == self.active;
                let over = matches!(self.hover, Some(Target::Tab(t) | Target::CloseTab(t)) if t == i);
                if active {
                    painter.tab(area, self.px(6.0), theme.background, theme.border, self.px(1.0));
                } else if over {
                    let inner = Rect { h: area.h - self.px(4.0), ..area };
                    painter.rounded(inner, self.px(5.0), theme.active);
                }
                let size = self.px(18.0);
                let close = Rect {
                    x: area.x + area.w - size - self.px(6.0),
                    y: (area.y + (area.h - size) / 2.0).round(),
                    w: size,
                    h: size,
                };
                let name = self.tabs[i].file.name();
                let shown = self.fit(&name, close.x - area.x - self.px(16.0));
                self.label(painter, &shown, area.x + self.px(12.0), area, !active);
                self.hot.push((area, Target::Tab(i)));
                self.hot.push((close, Target::CloseTab(i)));
                let (cx, cy) = (close.x + size / 2.0, close.y + size / 2.0);
                let over_close = self.hover == Some(Target::CloseTab(i));
                if over_close {
                    painter.rounded(close, self.px(4.0), theme.border);
                }
                if self.tabs[i].is_dirty() && !over_close {
                    let r = 3.5 * u;
                    let dot = Rect { x: cx - r, y: cy - r, w: 2.0 * r, h: 2.0 * r };
                    painter.rounded(dot, r, theme.text);
                } else if active || over {
                    cross(painter, cx, cy, 3.5 * u, u, theme);
                }
            }
        });

        let size = self.px(24.0);
        let after = strip.x + (count * width).min(room);
        let y = (bar.y + (bar.h - size) / 2.0 + self.px(1.0)).round();
        let add = Rect { x: after + self.px(4.0), y, w: size, h: size };
        if self.hover == Some(Target::NewTab) {
            painter.rounded(add, self.px(4.0), theme.active);
        }
        let (cx, cy, r) = (add.x + size / 2.0, add.y + size / 2.0, 5.0 * u);
        painter.line(&[(cx - r, cy), (cx + r, cy)], 1.3 * u, theme.text);
        painter.line(&[(cx, cy - r), (cx, cy + r)], 1.3 * u, theme.text);
        self.hot.push((add, Target::NewTab));
    }

    fn draw_find(&mut self, painter: &mut Painter) {
        self.field_caret = None;
        let Some(find) = &self.find else { return };
        let theme = self.ui.theme;
        let u = self.ui.scale;
        let (query, replacement) = (find.query.clone(), find.replacement.clone());
        let match_case = find.match_case;
        let editor = &self.tabs[self.active].editor;
        let count = editor.highlights.len();
        let current = editor.highlights.iter().position(|m| *m == editor.selection());
        let message = match (&find.message, current) {
            (Some(message), _) => message.clone(),
            _ if query.text().is_empty() => String::new(),
            _ if count == 0 => "No matches".into(),
            (None, Some(i)) => format!("{} of {count}", i + 1),
            (None, None) => format!("{count} found"),
        };

        let y = self.find_top();
        let bar = Rect { x: 0.0, y, w: self.width, h: self.px(FIND_HEIGHT) };
        painter.fill(bar, theme.background);
        painter.fill(Rect { y: y + bar.h - self.px(1.0), h: self.px(1.0), ..bar }, theme.border);
        self.hot.push((bar, Target::Nothing));

        // Everything but the two fields has a fixed width.
        let field_width = ((self.width - self.px(400.0)) / 2.0).clamp(self.px(90.0), self.px(240.0));
        let h = self.px(28.0);
        let place = |x: f32, w: f32| Rect { x, y: y + ((bar.h - h) / 2.0).round(), w, h };
        let mut x = self.px(10.0);

        self.draw_field(painter, &query, place(x, field_width), "Find", Target::FindField);
        x += field_width + self.px(8.0);
        self.label(painter, &message, x, place(x, 1.0), true);
        x += self.px(78.0);
        let small = self.px(26.0);
        for (target, up) in [(Target::PreviousMatch, true), (Target::NextMatch, false)] {
            let area = place(x, small);
            self.button(painter, area, target, false);
            let (cx, cy) = (area.x + small / 2.0, area.y + h / 2.0);
            let d = if up { 2.5 * u } else { -2.5 * u };
            let arrow = [(cx - 4.5 * u, cy + d), (cx, cy - d), (cx + 4.5 * u, cy + d)];
            painter.line(&arrow, 1.4 * u, theme.text);
            x += small + self.px(2.0);
        }
        let area = place(x, self.px(30.0));
        self.button(painter, area, Target::MatchCase, match_case);
        self.label(painter, "Aa", area.x + self.px(7.0), area, !match_case);
        x += area.w + self.px(14.0);

        self.draw_field(painter, &replacement, place(x, field_width), "Replace with", Target::ReplaceField);
        x += field_width + self.px(8.0);
        for (name, w, target) in
            [("Replace", 64.0, Target::ReplaceOne), ("All", 36.0, Target::ReplaceAll)]
        {
            let area = place(x, self.px(w));
            painter.rounded(area, self.px(4.0), theme.panel);
            self.button(painter, area, target, false);
            self.label(painter, name, area.x + self.px(9.0), area, false);
            x += area.w + self.px(4.0);
        }
        let area = place(self.width - small - self.px(10.0), small);
        self.button(painter, area, Target::CloseFind, false);
        cross(painter, area.x + small / 2.0, area.y + h / 2.0, 4.5 * u, u, theme);
    }

    fn button(&mut self, painter: &mut Painter, area: Rect, target: Target, on: bool) {
        if on || self.hover == Some(target) {
            painter.rounded(area, self.px(4.0), self.ui.theme.active);
        }
        self.hot.push((area, target));
    }

    fn draw_field(&mut self, painter: &mut Painter, field: &Field, area: Rect, hint: &str, target: Target) {
        let theme = self.ui.theme;
        let focused = match self.focus {
            Focus::Page | Focus::Comment | Focus::Checklist => false,
            Focus::Popup => target == Target::PopupField,
            Focus::Find => target == Target::FindField,
            Focus::Replace => target == Target::ReplaceField,
        };
        let thick = self.px(1.0);
        painter.rounded(area, self.px(5.0), if focused { theme.link } else { theme.border });
        let inner = Rect {
            x: area.x + thick,
            y: area.y + thick,
            w: area.w - 2.0 * thick,
            h: area.h - 2.0 * thick,
        };
        painter.rounded(inner, self.px(4.0), theme.background);
        self.hot.push((area, target));

        let left = area.x + self.px(8.0);
        if field.text().is_empty() {
            self.label(painter, hint, left, area, true);
        }
        let layout = self.ui.label(field.text(), TEXT, theme.text);
        let (start, end, caret) = field.measure(&layout);
        let h = self.px(18.0);
        let y = (area.y + (area.h - h) / 2.0).round();
        painter.clip(inner, |painter| {
            if focused {
                painter.fill(Rect { x: left + start, y, w: end - start, h }, theme.selection);
            }
            let y = area.y + (area.h - layout.height()) / 2.0;
            painter.text(&layout, left, y.round(), theme.text);
        });
        if focused {
            let x = (left + caret).min(area.x + area.w - self.px(4.0)).round();
            self.field_caret = Some(Rect { x, y, w: self.px(1.0).max(1.0), h });
        }
    }

    fn draw_outline(&mut self, painter: &mut Painter, page: Rect) {
        if !self.settings.outline {
            return;
        }
        let theme = self.ui.theme;
        let area = Rect { x: 0.0, w: page.x, ..page };
        painter.fill(area, theme.panel);
        let edge = self.px(1.0);
        painter.fill(Rect { x: area.w - edge, w: edge, ..area }, theme.border);
        self.hot.push((area, Target::Outline));

        let (row, pad) = (self.px(OUTLINE_ROW), self.px(8.0));
        let tab = &mut self.tabs[self.active];
        // A live pane has the document parsed already.
        let editor = match &tab.other {
            Some(other) if tab.editor.engine.source_mode => &other.editor,
            _ => &tab.editor,
        };
        let from = (tab.editor.doc.revision(), editor.engine.source_mode);
        if tab.outline.made_for != Some(from) {
            tab.outline.headings = editor.headings();
            tab.outline.made_for = Some(from);
        }
        let outline = &mut tab.outline;
        let head = tab.editor.head();
        let current = outline.headings.partition_point(|h| h.at <= head).checked_sub(1);
        if current != outline.current {
            outline.current = current;
            let top = current.unwrap_or(0) as f32 * row;
            outline.scroll = outline.scroll.clamp((top + row + 2.0 * pad - area.h).min(top), top);
        }
        let total = outline.headings.len() as f32 * row + 2.0 * pad;
        outline.scroll = outline.scroll.clamp(0.0, (total - area.h).max(0.0)).round();
        let scroll = outline.scroll;

        if outline.headings.is_empty() {
            let hint = Rect { y: area.y + pad, h: row, ..area };
            self.label(painter, "No headings yet", self.px(16.0), hint, true);
            return;
        }
        // Start at the left margin even if the document has no top level.
        let highest = outline.headings.iter().map(|h| h.level).min().unwrap_or(1);
        let first = ((scroll - pad) / row).max(0.0) as usize;
        let shown: Vec<(usize, Heading)> = (first..outline.headings.len())
            .take((area.h / row) as usize + 2)
            .map(|i| (i, outline.headings[i].clone()))
            .collect();
        painter.clip(area, |painter| {
            for (i, heading) in shown {
                let y = area.y + pad + i as f32 * row - scroll;
                let place = Rect { x: self.px(6.0), y, w: area.w - self.px(13.0), h: row };
                let target = Target::Heading(i);
                if self.hover == Some(target) || current == Some(i) {
                    painter.rounded(place, self.px(4.0), theme.active);
                }
                let left = place.x + self.px(10.0) + self.px(13.0) * f32::from(heading.level - highest);
                let text = self.fit(&heading.text, place.x + place.w - left - self.px(8.0));
                self.label(painter, &text, left, place, heading.level > highest);
                // Only the part inside the panel can be clicked.
                let top = place.y.max(area.y);
                let bottom = (place.y + place.h).min(area.y + area.h);
                self.hot.push((Rect { y: top, h: (bottom - top).max(0.0), ..place }, target));
            }
        });
    }

    fn draw_status(&mut self, painter: &mut Painter) {
        let h = self.px(STATUS_HEIGHT);
        let bar = Rect { x: 0.0, y: self.height - h, w: self.width, h };
        painter.fill(bar, self.ui.theme.panel);
        self.hot.push((bar, Target::Nothing));
        let tab = &mut self.tabs[self.active];
        let revision = tab.editor.doc.revision();
        if tab.words.0 != revision {
            tab.words = (revision, tab.editor.text().split_ascii_whitespace().count());
        }
        let words = tab.words.1;
        let folder = tab.file.path.as_ref().and_then(|p| p.parent());
        let folder = folder.map_or("Not saved yet".into(), |p| p.display().to_string());
        let view = tab.view();
        let theme = self.ui.theme;
        let mut right = self.width - self.px(6.0);
        for (name, which) in VIEWS.into_iter().rev() {
            let color = if which == view { theme.text } else { theme.muted };
            let label = self.ui.label(name, TEXT, color);
            let w = (label.width() + self.px(14.0)).round();
            let area = Rect { x: right - w, y: bar.y + self.px(3.0), w, h: h - self.px(6.0) };
            self.button(painter, area, Target::View(which), which == view);
            let y = bar.y + (h - label.height()) / 2.0;
            painter.text(&label, area.x + self.px(7.0), y, color);
            right = area.x - self.px(2.0);
        }
        let info = self.ui.label(&format!("{words} words"), TEXT, theme.muted);
        right -= info.width() + self.px(12.0);
        painter.text(&info, right, bar.y + (h - info.height()) / 2.0, theme.muted);
        // Said plainly while others can get at the documents.
        let (words, color) = match self.settings.agents {
            true => ("Agents on", theme.link),
            false => ("Agents off", theme.muted),
        };
        let on = self.ui.label(words, TEXT, color);
        let w = (on.width() + self.px(14.0)).round();
        right -= w + self.px(10.0);
        let area = Rect { x: right, y: bar.y + self.px(3.0), w, h: h - self.px(6.0) };
        self.button(painter, area, Target::Tool(Command::ConnectAgents), false);
        painter.text(&on, right + self.px(7.0), bar.y + (h - on.height()) / 2.0, color);
        let shown = self.fit(&folder, right - self.px(32.0));
        self.label(painter, &shown, self.px(12.0), bar, true);
    }
}

fn cross(painter: &mut Painter, x: f32, y: f32, r: f32, scale: f32, theme: Theme) {
    painter.line(&[(x - r, y - r), (x + r, y + r)], 1.2 * scale, theme.text);
    painter.line(&[(x - r, y + r), (x + r, y - r)], 1.2 * scale, theme.text);
}

fn theme_for(settings: &Settings) -> Theme {
    if settings.dark { theme::DARK } else { theme::LIGHT }
}

/// Windows ignores case in paths.
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}
