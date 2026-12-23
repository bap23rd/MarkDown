//! Tables too wide for the text column.

use std::sync::Arc;

use markdown::editor::{Editor, Move};
use markdown::images::Images;
use markdown::layout::Engine;

fn editor(columns: usize, width: f32) -> Editor {
    let line = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(columns));
    let text = format!("Above\n\n{}{}{}", line("heading"), line("---"), line("100%"));
    let images = Images::new(Arc::new(|| {}));
    let mut e = Editor::new(text, Engine::new(1.0), images);
    e.resize(width, 600.0);
    e.visible();
    e
}

/// The table's column edges and, if it scrolls, what can be seen of it.
fn table(e: &mut Editor) -> (Vec<f32>, Option<(f32, f32, f32)>) {
    let rows = e.visible();
    let layout = rows.filter_map(|i| e.drawn(i)).find_map(|(_, l, _)| l.grid.as_ref().map(|_| l));
    let layout = layout.expect("a table");
    for text_box in &layout.boxes {
        let words = text_box.layout.calculate_content_widths().min;
        assert!(words <= text_box.area.w, "{words} does not fit in {}", text_box.area.w);
    }
    let pan = layout.pan.map(|p| (p.left, p.view, p.at));
    (layout.grid.as_ref().unwrap().0.clone(), pan)
}

#[test]
fn a_small_table_stays_in_the_column() {
    let mut e = editor(3, 1400.0);
    let (xs, pan) = table(&mut e);
    assert!(pan.is_none());
    assert!(xs[0] == 0.0 && (xs[3] - e.column_width()).abs() <= 2.0, "{xs:?}");
}

#[test]
fn a_wide_table_spreads_into_the_window() {
    let mut e = editor(12, 1400.0);
    let (xs, pan) = table(&mut e);
    assert!(pan.is_none());
    assert!(xs[0] < 0.0 && xs[12] > e.column_width(), "{xs:?}");
    assert!(e.column_left() + xs[0] >= 0.0);
}

#[test]
fn the_scroll_bar_stays_in_view() {
    let row = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(30));
    let text = row("heading") + &row("---") + &row("100%").repeat(60);
    let images = Images::new(Arc::new(|| {}));
    let mut e = Editor::new(text, Engine::new(1.0), images);
    e.resize(900.0, 600.0);
    e.visible();
    let (track, _) = e.pan_bar(0).expect("a bar");
    assert!(track.y > 500.0 && track.y + track.h <= 600.0, "{}", track.y);
    assert!(e.pan_grab(track.x + 5.0, track.y + 2.0).is_some());
}

#[test]
fn a_wider_one_scrolls_and_follows_the_cursor() {
    let mut e = editor(30, 900.0);
    let (xs, pan) = table(&mut e);
    let (left, view, at) = pan.expect("scrolls");
    assert_eq!((xs[0], at), (left, 0.0));
    assert!(xs[30] - xs[0] > view);

    e.go(Move::DocEnd, false);
    assert!(table(&mut e).1.unwrap().2 > 0.0, "shows the last cell");
    let x = e.cursor_rect().x - e.column_left();
    assert!(x >= left && x <= left + view, "{x}");

    // Typing lays the row out again without losing the place.
    let at = table(&mut e).1.unwrap().2;
    e.insert("x");
    assert!((table(&mut e).1.unwrap().2 - at).abs() < 30.0);

    // As far back as it goes, and clicking finds what is then shown.
    let row = e.cursor_rect();
    assert!(e.pan_at(row.y, -10_000.0));
    assert_eq!(table(&mut e).1.unwrap().2, 0.0);
    e.point(e.column_left() + left + 20.0, row.y + 2.0 - e.scroll, false);
    let last = e.text().rfind("\n|").unwrap();
    assert!(e.head() > last && e.head() < last + 10, "{} {last}", e.head());

    // A wider window lays it out again.
    e.resize(2000.0, 600.0);
    assert!(table(&mut e).1.unwrap().1 > view);
}
