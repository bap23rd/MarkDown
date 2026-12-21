//! The window: turns input into editor commands and shows the result.
#![windows_subsystem = "windows"]

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use markdown::editor::{Editor, Move};
use markdown::file::File;
use markdown::images::Images;
use markdown::layout::{Engine, Rect};
use markdown::paint::{Painter, STATUS_HEIGHT, Status, scroll_thumb};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const BLINK: Duration = Duration::from_millis(530);
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

fn main() {
    let started = Instant::now();
    let event_loop = EventLoop::with_user_event().build().expect("a desktop to run on");
    let mut app = App {
        started,
        proxy: event_loop.create_proxy(),
        open_first: std::env::args_os().nth(1).map(PathBuf::from),
        timing: std::env::var_os("MARKDOWN_TIMING").is_some(),
        window: None,
    };
    event_loop.run_app(&mut app).expect("event loop");
}

struct App {
    started: Instant,
    proxy: EventLoopProxy<()>,
    open_first: Option<PathBuf>,
    /// Print how long things take, when `MARKDOWN_TIMING` is set.
    timing: bool,
    window: Option<Main>,
}

struct Main {
    // Dropped in this order: the surface must go before the window.
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
    painter: Painter,
    editor: Editor,
    file: File,
    clipboard: Option<arboard::Clipboard>,
    modifiers: ModifiersState,
    mouse: (f32, f32),
    clicks: u8,
    last_click: Instant,
    /// Offset of the mouse within the scroll bar's thumb while dragging it.
    scroll_grab: Option<f32>,
    /// Text being composed by an input method, not yet part of the document.
    composing: String,
    /// The page needs drawing again, not just the cursor.
    stale: bool,
    blink_on: bool,
    next_blink: Instant,
    focused: bool,
    words: (u64, usize),
    input_at: Option<Instant>,
    edited_at: Instant,
    timing: bool,
}

impl ApplicationHandler<()> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // Hidden until the first page is drawn, so there is no blank flash.
        let attributes = Window::default_attributes()
            .with_title("MarkDown")
            .with_inner_size(LogicalSize::new(1100.0, 750.0))
            .with_min_inner_size(LogicalSize::new(360.0, 240.0))
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attributes).expect("a window"));
        window.set_ime_allowed(true);
        window.set_cursor(CursorIcon::Text);
        let context = softbuffer::Context::new(window.clone()).expect("a display");
        let surface = softbuffer::Surface::new(&context, window.clone()).expect("a surface");

        let proxy = self.proxy.clone();
        let images = Images::new(Arc::new(move || {
            let _ = proxy.send_event(());
        }));
        let engine = Engine::new(window.scale_factor() as f32);
        let mut main = Main {
            surface,
            painter: Painter::new(1, 1),
            editor: Editor::new(String::new(), engine, images),
            file: File::default(),
            clipboard: None,
            modifiers: ModifiersState::empty(),
            mouse: (0.0, 0.0),
            clicks: 0,
            last_click: self.started,
            scroll_grab: None,
            composing: String::new(),
            stale: true,
            blink_on: true,
            next_blink: Instant::now() + BLINK,
            focused: true,
            words: (u64::MAX, 0),
            input_at: None,
            edited_at: self.started,
            timing: self.timing,
            window,
        };
        if let Some(path) = self.open_first.take() {
            main.open(&path);
        }
        main.resize(main.window.inner_size());
        main.present();
        main.window.set_visible(true);
        if self.timing {
            eprintln!("first page {:.1} ms after start", ms(self.started.elapsed()));
        }
        self.window = Some(main);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, (): ()) {
        // A picture finished loading.
        if let Some(main) = &mut self.window {
            main.refresh();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(main) = &mut self.window else { return };
        if !main.focused {
            return event_loop.set_control_flow(ControlFlow::Wait);
        }
        if Instant::now() >= main.next_blink {
            main.blink_on = !main.blink_on;
            main.next_blink = Instant::now() + BLINK;
            main.window.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(main.next_blink));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(main) = &mut self.window else { return };
        match event {
            WindowEvent::CloseRequested => {
                if main.may_discard() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                main.resize(size);
                main.present();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                main.editor.set_scale(scale_factor as f32);
                main.refresh();
            }
            WindowEvent::RedrawRequested => main.present(),
            WindowEvent::Focused(focused) => {
                main.focused = focused;
                main.blink_on = focused;
                main.next_blink = Instant::now() + BLINK;
                main.window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if main.may_discard() {
                    main.open(&path);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => main.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed =>
            {
                main.input_at = Some(Instant::now());
                main.key(event);
                main.edited_at = Instant::now();
                if !main.stale {
                    main.input_at = None; // Nothing to draw, so nothing to time.
                }
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                main.composing = text;
                main.refresh();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                main.composing.clear();
                main.editor.insert(&text);
                main.refresh();
            }
            WindowEvent::CursorMoved { position, .. } => {
                main.mouse_moved(position.x as f32, position.y as f32)
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => main.mouse_down(),
                ElementState::Released => main.mouse_up(),
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = 3.0 * main.editor.engine.line_height();
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * lines,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                main.input_at = Some(Instant::now());
                main.editor.scroll_by(-amount);
                main.stale = true;
                main.window.request_redraw();
            }
            _ => {}
        }
    }
}

impl Main {
    // ---- Showing -----------------------------------------------------------

    fn resize(&mut self, size: PhysicalSize<u32>) {
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return; // Minimised.
        };
        self.surface.resize(w, h).expect("resize");
        self.painter = Painter::new(size.width, size.height);
        let bar = STATUS_HEIGHT * self.editor.engine.scale;
        self.editor.resize(size.width as f32, size.height as f32 - bar);
        self.stale = true;
    }

    /// The document or view changed: draw again, with the cursor showing.
    fn refresh(&mut self) {
        self.stale = true;
        self.blink_on = true;
        self.next_blink = Instant::now() + BLINK;
        self.window.request_redraw();
    }

    fn present(&mut self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let begun = Instant::now();
        if self.stale {
            self.stale = false;
            let words = self.word_count();
            let dirty = if self.editor.doc.is_dirty() { " •" } else { "" };
            let left = format!("{}{dirty}", self.file.name());
            let mode = if self.editor.engine.source_mode { "Source" } else { "Live" };
            let right = format!("{words} words     {mode}");
            self.painter.draw(&mut self.editor, Status { left: &left, right: &right });
            let title = format!("{left} - MarkDown");
            if self.window.title() != title {
                self.window.set_title(&title);
            }
            self.place_ime();
        }
        let drawn = Instant::now();
        let caret = (self.blink_on && self.focused && self.editor.selection().is_empty())
            .then(|| self.caret());

        let width = usize::from(self.painter.pixmap.width());
        let mut buffer = self.surface.buffer_mut().expect("a buffer");
        for (to, from) in buffer.iter_mut().zip(self.painter.pixmap.data()) {
            *to = u32::from(from.r) << 16 | u32::from(from.g) << 8 | u32::from(from.b);
        }
        if let Some(caret) = caret {
            let c = self.editor.engine.theme.text;
            let color = u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
            let bottom = self.editor.height.min(caret.y + caret.h).max(0.0) as usize;
            for y in caret.y.max(0.0) as usize..bottom {
                let start = y * width + (caret.x.max(0.0) as usize).min(width);
                let end = (start + caret.w as usize).min((y + 1) * width);
                buffer[start..end].fill(color);
            }
        }
        self.window.pre_present_notify();
        buffer.present().expect("present");
        if let Some(at) = self.input_at.take()
            && self.timing
        {
            eprintln!(
                "input to frame {:.1} ms: edit {:.1}, wait {:.1}, draw {:.1}, show {:.1}",
                ms(at.elapsed()),
                ms(self.edited_at - at),
                ms(begun - self.edited_at),
                ms(drawn - begun),
                ms(drawn.elapsed()),
            );
        }
    }

    /// The cursor, in window pixels.
    fn caret(&mut self) -> Rect {
        let place = self.editor.cursor_rect();
        let w = (1.4 * self.editor.engine.scale).round().max(1.0);
        Rect { x: place.x.round(), y: (place.y - self.editor.scroll).round(), w, h: place.h }
    }

    /// Tell Windows where to put the input method's own window.
    fn place_ime(&mut self) {
        let caret = self.caret();
        self.window.set_ime_cursor_area(
            PhysicalPosition::new(caret.x, caret.y),
            PhysicalSize::new(caret.w, caret.h),
        );
    }

    fn word_count(&mut self) -> usize {
        let revision = self.editor.doc.revision();
        if self.words.0 != revision {
            self.words = (revision, self.editor.text().split_ascii_whitespace().count());
        }
        self.words.1
    }

    // ---- Keyboard ----------------------------------------------------------

    fn key(&mut self, event: KeyEvent) {
        let (ctrl, shift) = (self.modifiers.control_key(), self.modifiers.shift_key());
        // AltGr arrives as Ctrl+Alt and types characters.
        let command = ctrl && !self.modifiers.alt_key();
        let editor = &mut self.editor;
        match &event.logical_key {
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
                NamedKey::Tab if !ctrl => editor.tab(shift),
                NamedKey::Space if !ctrl => editor.insert(" "),
                _ => return,
            },
            Key::Character(c) if command => match c.to_lowercase().as_str() {
                "a" => editor.select_all(),
                "b" => editor.toggle_mark("**"),
                "i" => editor.toggle_mark("*"),
                "z" if shift => editor.redo(),
                "z" => editor.undo(),
                "y" => editor.redo(),
                "/" => editor.toggle_source(),
                "c" => return self.copy(),
                "x" => {
                    self.copy();
                    if !self.editor.selection().is_empty() {
                        self.editor.delete(Move::Left);
                    }
                }
                "v" => self.paste(),
                "s" => {
                    self.save(shift);
                }
                "o" => {
                    if self.may_discard()
                        && let Some(path) = dialog(&self.window).pick_file()
                    {
                        self.open(&path);
                    }
                }
                _ => return,
            },
            _ => match &event.text {
                Some(text) if !text.chars().any(char::is_control) => editor.insert(text),
                _ => return,
            },
        }
        self.refresh();
    }

    // ---- Mouse -------------------------------------------------------------

    fn mouse_down(&mut self) {
        let (x, y) = self.mouse;
        if y >= self.editor.height {
            return;
        }
        let width = self.editor.width;
        if let Some(thumb) = scroll_thumb(&mut self.editor, width)
            && x >= thumb.x - 4.0
        {
            let inside = y >= thumb.y && y < thumb.y + thumb.h;
            self.scroll_grab = Some(if inside { y - thumb.y } else { thumb.h / 2.0 });
            return self.drag_scroll(y);
        }
        let again = self.last_click.elapsed() < DOUBLE_CLICK;
        self.clicks = if again { self.clicks % 3 + 1 } else { 1 };
        self.last_click = Instant::now();
        self.editor.doc.seal();
        match self.clicks {
            1 => {
                self.editor.point(x, y, self.modifiers.shift_key());
                self.editor.dragging = true;
            }
            2 => self.editor.select_word_at(x, y),
            _ => self.editor.select_row_at(x, y),
        }
        self.refresh();
    }

    fn mouse_moved(&mut self, x: f32, y: f32) {
        // Moving to a new spot is not a double click.
        if (x - self.mouse.0).abs() + (y - self.mouse.1).abs() > 4.0 {
            self.clicks = 0;
        }
        self.mouse = (x, y);
        if self.scroll_grab.is_some() {
            self.drag_scroll(y);
        } else if self.editor.dragging {
            self.editor.point(x, y, true);
            if y < 0.0 || y > self.editor.height {
                self.editor.scroll_by(if y < 0.0 { y } else { y - self.editor.height });
            }
            self.refresh();
        }
    }

    fn mouse_up(&mut self) {
        self.scroll_grab = None;
        if self.editor.dragging {
            self.editor.dragging = false;
            self.refresh();
        }
    }

    fn drag_scroll(&mut self, y: f32) {
        let (width, view) = (self.editor.width, self.editor.height);
        if let (Some(grab), Some(thumb)) = (self.scroll_grab, scroll_thumb(&mut self.editor, width)) {
            let share = (y - grab) / (view - thumb.h).max(1.0);
            let target = share * (self.editor.content_height() - view);
            self.editor.scroll_by(target - self.editor.scroll);
            self.stale = true;
            self.window.request_redraw();
        }
    }

    // ---- Clipboard and files -----------------------------------------------

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    fn copy(&mut self) {
        let text = self.editor.selected_text().to_owned();
        if !text.is_empty()
            && let Some(clipboard) = self.clipboard()
        {
            let _ = clipboard.set_text(text);
        }
    }

    fn paste(&mut self) {
        if let Some(Ok(text)) = self.clipboard().map(|c| c.get_text()) {
            self.editor.paste(&text);
        }
    }

    fn open(&mut self, path: &Path) {
        match File::open(path) {
            Ok((file, text)) => {
                self.editor.open(text, Some(path));
                self.file = file;
            }
            Err(error) => self.report("Could not open", path, &error),
        }
        self.refresh();
    }

    /// Returns whether the document is now safely on disk.
    fn save(&mut self, choose: bool) -> bool {
        let known = self.file.path.clone().filter(|_| !choose);
        let target = known.or_else(|| {
            let name = if self.file.path.is_some() { self.file.name() } else { "Untitled.md".into() };
            dialog(&self.window).set_file_name(name).save_file()
        });
        let Some(path) = target else { return false };
        match self.file.save(&path, self.editor.text()) {
            Ok(()) => {
                self.editor.doc.mark_saved();
                if self.file.path.as_ref() != Some(&path) {
                    self.editor.images.set_document(Some(&path));
                    self.file.path = Some(path);
                }
                self.refresh();
                true
            }
            Err(error) => {
                self.report("Could not save", &path, &error);
                false
            }
        }
    }

    /// Ask about unsaved work before anything that would lose it.
    fn may_discard(&mut self) -> bool {
        if !self.editor.doc.is_dirty() {
            return true;
        }
        let answer = MessageDialog::new()
            .set_parent(&self.window)
            .set_level(MessageLevel::Warning)
            .set_title("MarkDown")
            .set_description(format!("Save changes to {}?", self.file.name()))
            .set_buttons(MessageButtons::YesNoCancel)
            .show();
        match answer {
            MessageDialogResult::Yes => self.save(false),
            MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn report(&self, what: &str, path: &Path, error: &std::io::Error) {
        MessageDialog::new()
            .set_parent(&self.window)
            .set_level(MessageLevel::Error)
            .set_title("MarkDown")
            .set_description(format!("{what} {}\n\n{error}", path.display()))
            .show();
    }
}

fn dialog(window: &Arc<Window>) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .set_parent(window)
        .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "mkdn", "txt"])
        .add_filter("All files", &["*"])
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
