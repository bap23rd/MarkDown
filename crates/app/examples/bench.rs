//! How long a keystroke takes to become a finished picture, without a window.
//!
//! `cargo run --release --example bench`

use std::sync::Arc;
use std::time::{Duration, Instant};

use markdown::editor::{Editor, Move};
use markdown::images::Images;
use markdown::layout::Engine;
use markdown::paint::{Painter, Status};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const SAMPLES: usize = 100;
/// People pause between keys, and an idle computer is slower to respond.
const PAUSE: Duration = Duration::from_millis(60);

fn main() {
    let page = include_str!("../../../Resources/TEST.md").replace("\r\n", "\n");
    let sizes = [("10 KB", 1), ("100 KB", 10), ("1 MB", 105)];
    println!("{:<8} {:>9} {:>9} {:>9} {:>9} {:>9}", "", "open", "typical", "slowest", "scroll", "to end");
    for (name, copies) in sizes {
        let text = page.repeat(copies);
        let mut painter = Painter::new(1100, 750);
        let start = Instant::now();
        let images = Images::new(Arc::new(|| {}));
        let mut editor = Editor::new(text, Engine::new(1.0), images);
        editor.resize(1100.0, 724.0);
        painter.draw(&mut editor, status());
        let open = ms(start);

        // Type in the middle, where rows on both sides have to be kept.
        let middle = editor.text().len() / 2;
        let at = middle + editor.text()[middle..].find("the ").unwrap();
        editor.select(at, at);
        editor.reveal_cursor();
        painter.draw(&mut editor, status());
        let mut typing = sample(|| {
            editor.insert("x");
            painter.draw(&mut editor, status());
        });
        typing.sort_by(f64::total_cmp);

        let mut scrolling = sample(|| {
            editor.scroll_by(80.0);
            painter.draw(&mut editor, status());
        });
        scrolling.sort_by(f64::total_cmp);

        let start = Instant::now();
        editor.go(Move::DocEnd, false);
        painter.draw(&mut editor, status());
        let end = ms(start);

        println!(
            "{name:<8} {open:>8.1}  {:>8.1}  {:>8.1}  {:>8.1}  {end:>8.1}   ms",
            typing[SAMPLES / 2],
            typing[SAMPLES - 1],
            scrolling[SAMPLES / 2],
        );
    }
}

fn status() -> Status<'static> {
    Status { left: "bench", right: "" }
}

fn sample(mut act: impl FnMut()) -> Vec<f64> {
    (0..SAMPLES)
        .map(|_| {
            std::thread::sleep(PAUSE);
            let start = Instant::now();
            act();
            ms(start)
        })
        .collect()
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
