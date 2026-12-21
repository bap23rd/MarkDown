//! Draw a document to a PNG without opening a window.
//!
//! `cargo run --release --example shot -- in.md out.png [width height scale] [source:N] [cursor:TEXT] [select:TEXT] [scroll:N]`

use std::path::Path;
use std::sync::Arc;

use markdown::editor::Editor;
use markdown::file::File;
use markdown::images::Images;
use markdown::layout::Engine;
use markdown::paint::{Painter, STATUS_HEIGHT, Status};
use markdown::theme::Color;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = Path::new(&args[0]);
    let number = |i: usize, default: f32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let (width, height, scale) = (number(2, 1000.0), number(3, 900.0), number(4, 1.0));

    let (_, text) = File::open(path).expect("readable file");
    let mut images = Images::new(Arc::new(|| {}));
    images.set_document(Some(path));
    let mut editor = Editor::new(text, Engine::new(scale), images);
    editor.resize(width, height - STATUS_HEIGHT * scale);
    let mut caret = false;
    for arg in &args {
        if arg == "source" {
            editor.toggle_source();
        } else if let Some(find) = arg.strip_prefix("cursor:") {
            let at = editor.text().find(find).expect("text to put the cursor in");
            editor.select(at, at);
            editor.reveal_cursor();
            caret = true;
        } else if let Some(find) = arg.strip_prefix("select:") {
            let at = editor.text().find(find).expect("text to select");
            editor.select(at, at + find.len());
            editor.reveal_cursor();
        } else if let Some(amount) = arg.strip_prefix("scroll:") {
            editor.scroll_by(amount.parse().unwrap());
        }
    }
    if !caret && editor.selection().is_empty() {
        // Park the cursor out of the way, so nothing is revealed.
        editor.dragging = true;
    }
    let mut painter = Painter::new(width as u32, height as u32);
    let status = || Status { left: "shot", right: "Live" };
    painter.draw(&mut editor, status());
    // Give pictures time to load, then draw them.
    std::thread::sleep(std::time::Duration::from_millis(700));
    painter.draw(&mut editor, status());
    if caret {
        let cursor = editor.cursor_rect();
        let pixel = Color::rgb(220, 0, 0);
        for y in 0..cursor.h as u16 {
            for x in 0..2 {
                let (x, y) = (cursor.x as u16 + x, (cursor.y - editor.scroll) as u16 + y);
                let rgba = vello_cpu::peniko::color::PremulRgba8 { r: pixel.r, g: pixel.g, b: pixel.b, a: 255 };
                painter.pixmap.set_pixel(x, y, rgba);
            }
        }
    }
    std::fs::write(&args[1], painter.pixmap.into_png().unwrap()).unwrap();
}
