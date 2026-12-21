//! Draw the whole window to a PNG without opening one.
//!
//! `cargo run --profile quick --example shot -- out.png WIDTH HEIGHT SCALE [step…] file.md…`
//!
//! Steps run in order after the files open: `cursor:TEXT`, `select:TEXT`,
//! `find:TEXT`, `menu:F`, `scroll:N`, `type:TEXT`, `dark`, `source`, `outline`,
//! `replace`, `split`, `toolbar`, `hover:X,Y`, `click:X,Y`.

use std::path::Path;
use std::sync::Arc;

use markdown::paint::Painter;
use markdown::settings::Settings;
use markdown::shell::{Command, Shell};
use vello_cpu::peniko::color::PremulRgba8;
use winit::keyboard::{Key, ModifiersState};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args[i].parse::<f32>().expect("a number");
    let (width, height, scale) = (number(1), number(2), number(3));
    let mut shell = Shell::new(scale, Settings::default(), Arc::new(|| {}));
    shell.resize(width, height);
    let (files, steps): (Vec<&String>, Vec<&String>) =
        args[4..].iter().partition(|a| Path::new(a).is_file());
    for file in files {
        shell.open(Path::new(file)).expect("readable file");
    }
    for step in steps {
        let (name, value) = step.split_once(':').unwrap_or((step, ""));
        let at = |shell: &mut Shell| shell.editor().text().find(value).expect("text to find");
        match name {
            "cursor" | "select" => {
                let start = at(&mut shell);
                let end = if name == "select" { start + value.len() } else { start };
                shell.editor().select(start, end);
                shell.editor().reveal_cursor();
            }
            "find" => {
                shell.run(Command::Find);
                shell.insert(value);
            }
            "menu" => {
                shell.key(&Key::Character(value.into()), None, ModifiersState::ALT);
            }
            "click" => {
                shell.draw(&mut Painter::new(width as u32, height as u32));
                let (x, y) = value.split_once(',').expect("x,y");
                shell.mouse_moved(x.parse().unwrap(), y.parse().unwrap());
                shell.mouse_down(false);
                shell.mouse_up();
            }
            "scroll" => shell.scroll(value.parse().expect("a number")),
            "type" => shell.insert(value),
            "dark" => drop(shell.run(Command::Dark)),
            "outline" => drop(shell.run(Command::Outline)),
            "source" => drop(shell.run(Command::Source)),
            "split" => drop(shell.run(Command::Split)),
            "toolbar" => drop(shell.run(Command::Toolbar)),
            "hover" => {
                shell.draw(&mut Painter::new(width as u32, height as u32));
                let (x, y) = value.split_once(',').expect("x,y");
                shell.mouse_moved(x.parse().unwrap(), y.parse().unwrap());
            }
            "replace" => drop(shell.run(Command::Replace)),
            _ => panic!("unknown step {step}"),
        }
    }
    let mut painter = Painter::new(width as u32, height as u32);
    shell.draw(&mut painter);
    // Give pictures time to load, then draw them.
    std::thread::sleep(std::time::Duration::from_millis(500));
    shell.draw(&mut painter);
    if let Some(caret) = shell.caret() {
        for y in caret.y as u16..(caret.y + caret.h) as u16 {
            for x in caret.x as u16..(caret.x + caret.w) as u16 {
                painter.pixmap.set_pixel(x, y, PremulRgba8 { r: 220, g: 0, b: 0, a: 255 });
            }
        }
    }
    std::fs::write(&args[0], painter.pixmap.into_png().unwrap()).unwrap();
}
