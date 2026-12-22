//! How long a keystroke takes to become a finished picture, without a window.
//!
//! `cargo run --release --example bench`

use std::sync::Arc;
use std::time::{Duration, Instant};

use markdown::editor::Move;
use markdown::paint::Painter;
use markdown::settings::Settings;
use markdown::shell::Shell;

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const SAMPLES: usize = 50;
/// People pause between keys, and an idle computer is slower to respond.
const PAUSE: Duration = Duration::from_millis(60);

fn main() {
    let page = include_str!("../tests/fixtures/sample.md").replace("\r\n", "\n");
    let sizes = [("10 KB", 1), ("100 KB", 10), ("1 MB", 105)];
    println!("{:<8} {:>9} {:>9} {:>9} {:>9} {:>9}", "", "open", "typical", "slowest", "scroll", "to end");
    for (name, copies) in sizes {
        let text = page.repeat(copies);
        let mut painter = Painter::new(1100, 750);
        let start = Instant::now();
        let mut shell = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
        shell.resize(1100.0, 750.0);
        shell.paste(&text);
        shell.draw(&mut painter);
        let open = ms(start);

        // Type in the middle, where rows on both sides have to be kept.
        let middle = text.len() / 2;
        let at = middle + text[middle..].find("the ").unwrap();
        shell.editor().select(at, at);
        shell.editor().reveal_cursor();
        shell.draw(&mut painter);
        let mut typing = sample(|| {
            shell.editor().insert("x");
            shell.draw(&mut painter);
        });
        typing.sort_by(f64::total_cmp);

        let mut scrolling = sample(|| {
            shell.editor().scroll_by(80.0);
            shell.draw(&mut painter);
        });
        scrolling.sort_by(f64::total_cmp);

        let start = Instant::now();
        shell.editor().go(Move::DocEnd, false);
        shell.draw(&mut painter);
        let end = ms(start);

        println!(
            "{name:<8} {open:>8.1}  {:>8.1}  {:>8.1}  {:>8.1}  {end:>8.1}   ms",
            typing[SAMPLES / 2],
            typing[SAMPLES - 1],
            scrolling[SAMPLES / 2],
        );
    }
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
