//! The window: turns input into editor commands and shows the result.
#![windows_subsystem = "windows"]

mod modal;
mod setup;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::modal::modal;
use markdown::assets::{self, Source};
use markdown::connect::{self, Places};
use markdown::layout::Rect;
use markdown::{mcp, remote};
use markdown::package;
use markdown::paint::Painter;
use markdown::settings::Settings;
use markdown::shell::{Command, Outcome, Shell};
use markdown_core::parse::Side;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{CursorIcon, Icon, Theme, Window, WindowId};

struct CopiedPicture {
    /// Changes whenever anything puts something on the clipboard.
    sequence: u32,
    folder: Option<PathBuf>,
    written: String,
}

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const BLINK: Duration = Duration::from_millis(530);

fn main() -> ExitCode {
    let started = Instant::now();
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    // How an agent starts it: no window, only a go-between.
    if arguments.first().is_some_and(|a| a == "--mcp") {
        return bridge();
    }
    if let Some(code) = setup::run(&arguments) {
        return code;
    }
    let event_loop = EventLoop::<Event>::with_user_event().build().expect("a desktop to run on");
    let mut app = App {
        started,
        proxy: event_loop.create_proxy(),
        open_first: arguments.into_iter().map(PathBuf::from).collect(),
        timing: std::env::var_os("MARKDOWN_TIMING").is_some(),
        window: None,
    };
    event_loop.run_app(&mut app).expect("event loop");
    ExitCode::SUCCESS
}

enum Event {
    /// Something ready to draw.
    Wake,
    Agent(remote::Request),
}

/// Where the settings are, and so where a running app says it can be reached.
fn settings_folder() -> Option<PathBuf> {
    Settings::default_file()?.parent().map(Path::to_owned)
}

fn bridge() -> ExitCode {
    let Some(folder) = settings_folder() else { return ExitCode::FAILURE };
    match mcp::serve(&folder, std::io::stdin().lock(), std::io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

struct App {
    started: Instant,
    proxy: EventLoopProxy<Event>,
    open_first: Vec<PathBuf>,
    /// Print how long things take, when `MARKDOWN_TIMING` is set.
    timing: bool,
    window: Option<Main>,
}

struct Main {
    /// Listening for agents, while they are allowed.
    server: Option<remote::Server>,
    proxy: EventLoopProxy<Event>,
    // Dropped in this order: the surface must go before the window.
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
    painter: Painter,
    shell: Shell,
    clipboard: Option<arboard::Clipboard>,
    /// The picture last copied from here, so that pasting it back into the same
    /// folder links the file again rather than making another.
    copied: Option<CopiedPicture>,
    modifiers: ModifiersState,
    /// Files are being dropped, and the first has been placed.
    dropping: bool,
    /// The page needs drawing again, not just the cursor.
    stale: bool,
    /// Where the cursor was last put on screen.
    caret: Option<Rect>,
    blink_on: bool,
    next_blink: Instant,
    focused: bool,
    input_at: Option<Instant>,
    edited_at: Instant,
    timing: bool,
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // From the program file, where the build script puts it.
        let scale = event_loop.primary_monitor().map_or(1.0, |m| m.scale_factor());
        let icon = |size: f64| {
            let size = (size * scale).round() as u32;
            Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok()
        };
        // Hidden until the first page is drawn, so there is no blank flash.
        let attributes = Window::default_attributes()
            .with_title("MarkDown")
            .with_window_icon(icon(16.0))
            .with_taskbar_icon(icon(32.0))
            .with_inner_size(LogicalSize::new(1100.0, 750.0))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0))
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attributes).expect("a window"));
        window.set_ime_allowed(true);
        window.set_cursor(CursorIcon::Text);
        let context = softbuffer::Context::new(window.clone()).expect("a display");
        let surface = softbuffer::Surface::new(&context, window.clone()).expect("a surface");

        let proxy = self.proxy.clone();
        let wake = Arc::new(move || {
            let _ = proxy.send_event(Event::Wake);
        });
        let settings = Settings::load(Settings::default_file());
        window.set_theme(Some(window_theme(settings.dark)));
        let mut main = Main {
            server: None,
            proxy: self.proxy.clone(),
            surface,
            painter: Painter::new(1, 1),
            shell: Shell::new(window.scale_factor() as f32, settings, wake),
            clipboard: None,
            copied: None,
            modifiers: ModifiersState::empty(),
            dropping: false,
            stale: true,
            caret: None,
            blink_on: true,
            next_blink: Instant::now() + BLINK,
            focused: true,
            input_at: None,
            edited_at: self.started,
            timing: self.timing,
            window,
        };
        for path in self.open_first.drain(..) {
            main.open(&path);
        }
        main.shell.agent_places = Places::usual();
        main.listen();
        main.resize(main.window.inner_size());
        main.present();
        main.window.set_visible(true);
        if self.timing {
            eprintln!("first page {:.1} ms after start", ms(self.started.elapsed()));
        }
        self.window = Some(main);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: Event) {
        let Some(main) = &mut self.window else { return };
        if let Event::Agent(request) = event {
            // Turned off while this was on its way.
            if main.server.is_none() {
                return;
            }
            request.serve(|tool, args, who| main.shell.agent(tool, args, who));
        }
        main.refresh();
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
                if main.may_close_all() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                main.resize(size);
                main.present();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                main.shell.set_scale(scale_factor as f32);
                main.refresh();
            }
            WindowEvent::RedrawRequested => main.present(),
            WindowEvent::Focused(focused) => {
                main.focused = focused;
                // With several windows, agents reach the one last used.
                if focused && let Some(server) = &main.server {
                    let _ = server.announce();
                }
                main.blink_on = focused;
                main.next_blink = Instant::now() + BLINK;
                main.window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if assets::is_picture(&path) {
                    // Several files arrive one at a time; only the first says where.
                    if !std::mem::replace(&mut main.dropping, true)
                        && let Some((x, y)) = mouse_position(&main.window)
                    {
                        main.shell.drop_at(x, y);
                    }
                    main.add_picture(Source::File(path));
                } else {
                    main.open(&path);
                }
                main.refresh();
            }
            WindowEvent::HoveredFile(_) => main.dropping = false,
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
            WindowEvent::Ime(Ime::Commit(text)) => {
                main.shell.insert(&text);
                main.refresh();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let outcome = main.shell.mouse_moved(position.x as f32, position.y as f32);
                main.act(outcome);
                let icon = match main.shell.resize_corner() {
                    Some(Side::Left) => CursorIcon::NeswResize,
                    Some(Side::Right) => CursorIcon::NwseResize,
                    None if main.shell.over_control() => CursorIcon::Pointer,
                    None if main.shell.over_text() => CursorIcon::Text,
                    None => CursorIcon::Default,
                };
                main.window.set_cursor(icon);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let outcome = match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        main.shell.mouse_down(main.modifiers.shift_key())
                    }
                    (MouseButton::Left, ElementState::Released) => main.shell.mouse_up(),
                    (MouseButton::Right, ElementState::Pressed) => main.shell.right_down(),
                    (MouseButton::Middle, ElementState::Pressed) => main.shell.middle_down(),
                    _ => Outcome::Ignored,
                };
                main.act(outcome);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = 3.0 * main.shell.editor().engine.line_height();
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * lines, y * lines),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
                };
                // Sideways, or with Shift, moves a wide table under the mouse.
                let sideways = if main.modifiers.shift_key() { x + y } else { x };
                let across = main.modifiers.shift_key() || x.abs() > y.abs();
                if !(across && main.shell.pan(-sideways)) {
                    main.shell.scroll(-y);
                }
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
        self.shell.resize(size.width as f32, size.height as f32);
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
        let mut changed = vec![];
        if self.stale {
            self.stale = false;
            self.shell.draw(&mut self.painter);
            changed.extend_from_slice(self.painter.changed());
            let title = self.shell.title();
            if self.window.title() != title {
                self.window.set_title(&title);
            }
            self.place_ime();
        }
        let drawn = Instant::now();
        let caret = self.shell.caret().filter(|_| self.blink_on && self.focused);

        let width = usize::from(self.painter.pixmap.width());
        let mut buffer = self.surface.buffer_mut().expect("a buffer");
        // The buffer still holds the last frame, unless it is new.
        let height = buffer.len() / width;
        if buffer.age() != 1 {
            changed.clear();
            changed.push(0..height);
        } else if let Some(old) = self.caret {
            changed.push(old.y as usize..((old.y + old.h).ceil() as usize).min(height));
        }
        self.caret = caret;
        for rows in changed {
            let pixels = rows.start * width..rows.end * width;
            let from = self.painter.pixmap.data().get(pixels.clone()).unwrap_or_default();
            for (to, from) in buffer.get_mut(pixels).unwrap_or_default().iter_mut().zip(from) {
                *to = u32::from(from.r) << 16 | u32::from(from.g) << 8 | u32::from(from.b);
            }
        }
        if let Some(caret) = caret {
            let c = self.shell.editor().engine.theme.text;
            let color = u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
            for y in caret.y as usize..(caret.y + caret.h) as usize {
                let start = y * width + (caret.x.max(0.0) as usize).min(width);
                let end = (start + caret.w as usize).min((y + 1) * width);
                if let Some(line) = buffer.get_mut(start..end) {
                    line.fill(color);
                }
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

    /// Tell Windows where to put the input method's own window.
    fn place_ime(&mut self) {
        if let Some(caret) = self.shell.caret() {
            self.window.set_ime_cursor_area(
                PhysicalPosition::new(caret.x, caret.y),
                PhysicalSize::new(caret.w, caret.h),
            );
        }
    }

    // ---- Doing things ------------------------------------------------------

    fn key(&mut self, event: KeyEvent) {
        let text = event.text.as_deref();
        let outcome = self.shell.key(&event.logical_key, text, self.modifiers);
        self.act(outcome);
    }

    fn act(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Ignored => return,
            Outcome::Done => {}
            Outcome::Ask(command) => self.run(command),
        }
        let theme = window_theme(self.shell.settings.dark);
        if self.window.theme() != Some(theme) {
            self.window.set_theme(Some(theme));
        }
        self.listen();
        self.refresh();
    }

    fn run(&mut self, command: Command) {
        match command {
            Command::SaveSkill => self.save_skill(),
            Command::CopySetup => {
                if let Some(places) = &self.shell.agent_places {
                    let text = places.manual();
                    self.set_clipboard(text);
                    self.shell.setup_copied();
                }
            }
            Command::Open => {
                let dialog = open_dialog(&self.window);
                let paths = modal(&self.window, || dialog.pick_files()).unwrap_or_default();
                paths.iter().for_each(|path| self.open(path));
            }
            Command::OpenRecent(i) => {
                if let Some(path) = self.shell.settings.recent.get(i).cloned() {
                    self.open(&path);
                }
            }
            Command::Save => {
                self.save(false);
            }
            Command::SaveAs => {
                self.save(true);
            }
            Command::CloseTab(i) => {
                if self.may_close(i) {
                    self.shell.close_tab(i);
                }
            }
            Command::Copy => {
                self.copy();
            }
            Command::CopySource => {
                let text = self.shell.copied_source();
                self.set_clipboard(text);
            }
            Command::CopyPlain(flavor) => {
                let text = self.shell.plain_copy(flavor);
                self.set_clipboard(text);
            }
            Command::Export(flavor) => self.export(flavor),
            Command::Cut => {
                // Nothing is removed that could not be copied.
                if self.copy() {
                    self.shell.cut();
                }
            }
            Command::Paste => self.paste(),
            Command::Picture => {
                let dialog = rfd::FileDialog::new()
                    .set_parent(&self.window)
                    .add_filter("Pictures", assets::PICTURES);
                let files = modal(&self.window, || dialog.pick_files());
                for file in files.unwrap_or_default() {
                    self.add_picture(Source::File(file));
                }
            }
            // The shell does the rest itself.
            _ => {}
        }
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    /// Returns false if there was something to copy and it failed.
    fn copy(&mut self) -> bool {
        if let Some((path, written)) = self.shell.copied_picture() {
            return self.copy_picture(&path, written);
        }
        let text = self.shell.copied();
        self.set_clipboard(text);
        true
    }

    fn copy_picture(&mut self, path: &Path, written: String) -> bool {
        let result = picture_at(path).and_then(|picture| {
            let clipboard = self.clipboard().ok_or_else(|| {
                std::io::Error::other("The clipboard is not available.")
            })?;
            clipboard.set_image(picture).map_err(std::io::Error::other)
        });
        if let Err(error) = result {
            self.report("Could not copy", path, &error);
            return false;
        }
        let folder = self.shell.tab().file.folder().map(Path::to_owned);
        self.copied = Some(CopiedPicture { sequence: clipboard_sequence(), folder, written });
        true
    }

    fn set_clipboard(&mut self, text: String) {
        if !text.is_empty()
            && let Some(clipboard) = self.clipboard()
        {
            let _ = clipboard.set_text(text);
        }
    }

    fn paste(&mut self) {
        let folder = self.shell.tab().file.folder().map(Path::to_owned);
        let own = self.copied.as_ref().filter(|c| {
            c.sequence == clipboard_sequence() && c.folder == folder && self.shell.on_page()
        });
        if let Some(own) = own {
            return self.shell.paste(&own.written);
        }
        let Some(clipboard) = self.clipboard() else { return };
        // Spreadsheets and the like offer a picture of their text as well.
        if let Ok(text) = clipboard.get_text() {
            return self.shell.paste(&text);
        }
        let files = clipboard.get().file_list().unwrap_or_default();
        let picture = clipboard.get_image();
        if !self.shell.on_page() {
            return;
        }
        let pictures: Vec<PathBuf> =
            files.into_iter().filter(|file| assets::is_picture(file)).collect();
        if !pictures.is_empty() {
            pictures.into_iter().for_each(|file| self.add_picture(Source::File(file)));
        } else if let Ok(picture) = picture {
            self.add_picture(Source::Pixels {
                width: picture.width as u32,
                height: picture.height as u32,
                rgba: picture.bytes.into_owned(),
            });
        }
    }

    fn add_picture(&mut self, source: Source) {
        let name = match &source {
            Source::File(file) => file.clone(),
            Source::Pixels { .. } => PathBuf::from("the pasted image"),
        };
        if let Err(error) = self.shell.add_picture(source) {
            self.report("Could not add", &name, &error);
        }
    }

    fn open(&mut self, path: &Path) {
        if let Err(error) = self.shell.open(path) {
            self.report("Could not open", path, &error);
        }
        self.refresh();
    }

    /// Returns whether the active document is now safely on disk.
    fn save(&mut self, choose: bool) -> bool {
        let file = &self.shell.tab().file;
        let known = file.path.clone().filter(|_| !choose);
        let name = if file.path.is_some() { file.name() } else { "Untitled.md".into() };
        let package = file.path.as_deref().is_some_and(package::is_package);
        let target = known.or_else(|| {
            let dialog = save_dialog(&self.window, package).set_file_name(name);
            modal(&self.window, || dialog.save_file())
        });
        let Some(mut path) = target else { return false };
        if !package::is_package(&path) && self.shell.has_extras() {
            let Some(chosen) = self.keep_comments(path) else { return false };
            path = chosen;
        }
        if self.shell.overwrites_changes(&path) {
            let (replace, copy) = ("Replace".to_owned(), "Save a Copy…".to_owned());
            let text = format!(
                "{} was changed outside MarkDown since you opened it. Replacing it loses those \
                 changes.",
                self.shell.tab().file.name()
            );
            let dialog = MessageDialog::new()
                .set_parent(&self.window)
                .set_level(MessageLevel::Warning)
                .set_title("MarkDown")
                .set_description(text)
                .set_buttons(MessageButtons::YesNoCancelCustom(
                    // First, so that Enter does no harm.
                    copy.clone(),
                    replace.clone(),
                    "Cancel".into(),
                ));
            match modal(&self.window, || dialog.show()) {
                MessageDialogResult::Custom(answer) if answer == replace => {}
                MessageDialogResult::Custom(answer) if answer == copy => return self.save(true),
                _ => return false,
            }
        }
        match self.shell.save(path.clone()) {
            Ok(()) => true,
            Err(error) => {
                self.report("Could not save", &path, &error);
                false
            }
        }
    }

    /// Plain Markdown cannot hold comments: offer a package instead. `None`
    /// to not save at all.
    fn keep_comments(&mut self, path: PathBuf) -> Option<PathBuf> {
        let (package, without) = ("Save as .mdp".to_owned(), "Save without them".to_owned());
        let dialog = MessageDialog::new()
            .set_parent(&self.window)
            .set_level(MessageLevel::Warning)
            .set_title("MarkDown")
            .set_description("A plain Markdown file cannot keep comments or a checklist. A .mdp file can.")
            .set_buttons(MessageButtons::YesNoCancelCustom(
                package.clone(),
                without.clone(),
                "Cancel".into(),
            ));
        match modal(&self.window, || dialog.show()) {
            MessageDialogResult::Custom(answer) if answer == package => {
                let name = path.with_extension("mdp");
                let mut dialog = save_dialog(&self.window, true)
                    .set_file_name(name.file_name()?.to_string_lossy());
                if let Some(folder) = path.parent() {
                    dialog = dialog.set_directory(folder);
                }
                modal(&self.window, || dialog.save_file())
            }
            MessageDialogResult::Custom(answer) if answer == without => Some(path),
            _ => None,
        }
    }

    fn export(&mut self, flavor: markdown_core::export::Flavor) {
        let file = &self.shell.tab().file;
        let path = file.path.clone().unwrap_or_else(|| "Untitled.mdp".into());
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        // Beside a plain file, the copy needs a name of its own.
        let own = package::is_package(&path);
        let name = if own { format!("{stem}.md") } else { format!("{stem} (plain).md") };
        let mut dialog = rfd::FileDialog::new()
            .set_parent(&self.window)
            .add_filter("Markdown", &["md"])
            .set_file_name(name);
        if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
            dialog = dialog.set_directory(folder);
        }
        let Some(target) = modal(&self.window, || dialog.save_file()) else { return };
        if let Err(error) = self.shell.export(target.clone(), flavor) {
            self.report("Could not export", &target, &error);
        }
    }

    fn save_skill(&mut self) {
        let dialog = rfd::FileDialog::new()
            .set_parent(&self.window)
            .add_filter("Zip, to upload", &["zip"])
            .add_filter("Instructions", &["md"])
            .set_file_name("markdown-editor.zip");
        let Some(path) = modal(&self.window, || dialog.save_file()) else { return };
        match connect::save_skill(&path) {
            Ok(()) => self.shell.skill_saved(),
            Err(error) => self.report("Could not save", &path, &error),
        }
    }

    /// Start or stop listening, to match the setting.
    fn listen(&mut self) {
        if self.shell.settings.agents == self.server.is_some() {
            return;
        }
        if !self.shell.settings.agents {
            self.server = None;
            return;
        }
        let Some(folder) = settings_folder() else { return };
        let proxy = self.proxy.clone();
        let deliver = move |request| {
            let _ = proxy.send_event(Event::Agent(request));
        };
        match remote::Server::start(&folder, deliver) {
            Ok(server) => self.server = Some(server),
            Err(error) => {
                self.shell.settings.agents = false;
                self.report("Could not allow agents, using", &folder, &error);
            }
        }
    }

    /// Ask about unsaved work before anything that would lose it.
    fn may_close(&mut self, tab: usize) -> bool {
        if !self.shell.tabs[tab].is_dirty() {
            return true;
        }
        // Show what is being asked about.
        self.shell.show_tab(tab);
        self.stale = true;
        self.present();
        let dialog = MessageDialog::new()
            .set_parent(&self.window)
            .set_level(MessageLevel::Warning)
            .set_title("MarkDown")
            .set_description(format!("Save changes to {}?", self.shell.tab().file.name()))
            .set_buttons(MessageButtons::YesNoCancel);
        match modal(&self.window, || dialog.show()) {
            MessageDialogResult::Yes => self.save(false),
            MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn may_close_all(&mut self) -> bool {
        let all = (0..self.shell.tabs.len()).all(|tab| self.may_close(tab));
        self.refresh();
        all
    }

    fn report(&self, what: &str, path: &Path, error: &std::io::Error) {
        let dialog = MessageDialog::new()
            .set_parent(&self.window)
            .set_level(MessageLevel::Error)
            .set_title("MarkDown")
            .set_description(format!("{what} {}\n\n{error}", path.display()));
        modal(&self.window, || dialog.show());
    }
}

/// Where the mouse is inside the window. While files are dragged over it, the
/// window is not told.
fn mouse_position(window: &Window) -> Option<(f32, f32)> {
    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
    }
    let mut point = Point::default();
    // SAFETY: Windows writes two integers to the pointer, which is valid.
    let known = unsafe { GetCursorPos(&mut point) } != 0;
    let corner = window.inner_position().ok()?;
    known.then(|| ((point.x - corner.x) as f32, (point.y - corner.y) as f32))
}

/// The pixels of a picture file, ready for the clipboard.
fn picture_at(path: &Path) -> std::io::Result<arboard::ImageData<'static>> {
    let picture = image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()
        .map_err(std::io::Error::other)?
        .into_rgba8();
    Ok(arboard::ImageData {
        width: picture.width() as usize,
        height: picture.height() as usize,
        bytes: picture.into_raw().into(),
    })
}

fn clipboard_sequence() -> u32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: takes nothing and only reads a counter.
    unsafe { GetClipboardSequenceNumber() }
}

fn window_theme(dark: bool) -> Theme {
    if dark { Theme::Dark } else { Theme::Light }
}

const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn", "txt"];

fn open_dialog(window: &Arc<Window>) -> rfd::FileDialog {
    let both: Vec<&str> = MARKDOWN.iter().copied().chain(["mdp"]).collect();
    rfd::FileDialog::new()
        .set_parent(window)
        .add_filter("Documents", &both)
        .add_filter("All files", &["*"])
}

/// The kind the document already is comes first, and names a new one.
fn save_dialog(window: &Arc<Window>, package: bool) -> rfd::FileDialog {
    let mut kinds = [("Markdown", MARKDOWN), ("MarkDown package", &["mdp"][..])];
    if package {
        kinds.reverse();
    }
    let dialog = rfd::FileDialog::new().set_parent(window);
    kinds.iter().fold(dialog, |dialog, (name, extensions)| dialog.add_filter(*name, extensions))
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
