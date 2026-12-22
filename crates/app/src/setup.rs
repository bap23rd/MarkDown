//! What people see of installing and removing the app.
//!
//! The program is its own installer: under a name with "setup" in it, or with
//! `--install`, it installs itself. `--quiet` asks and says nothing.

use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

use markdown::connect::{AGENTS, Places};
use markdown::install::{Place, VERSION};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

const NO_WINDOW: u32 = 0x0800_0000;

/// Install or remove the app if that is what it was started for.
pub fn run(arguments: &[OsString]) -> Option<ExitCode> {
    let quiet = arguments.iter().any(|a| a == "--quiet");
    let named_setup = || {
        let program = std::env::current_exe().unwrap_or_default();
        let name = program.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        name.contains("setup")
    };
    let first = arguments.first().filter(|a| *a != "--quiet");
    let done = match first {
        Some(first) if first == "--uninstall" => uninstall(quiet),
        Some(first) if first == "--install" => install(quiet),
        None if named_setup() => install(quiet),
        _ => return None,
    };
    let Err(problem) = done else { return Some(ExitCode::SUCCESS) };
    if !quiet {
        dialog("MarkDown setup did not finish", &problem).set_level(MessageLevel::Error).show();
    }
    Some(ExitCode::FAILURE)
}

fn dialog(title: &str, text: &str) -> MessageDialog {
    MessageDialog::new().set_title(title).set_description(text)
}

fn place() -> Result<Place, String> {
    Place::usual().ok_or_else(|| "Windows did not say where your apps are kept.".into())
}

fn install(quiet: bool) -> Result<(), String> {
    let place = place()?;
    let action = "Install".to_owned();
    let before = match place.installed().as_deref() {
        None => String::new(),
        Some(VERSION) => "This version is already installed, and will be replaced.\n\n".into(),
        Some("") => "This replaces the version you have now.\n\n".into(),
        Some(old) => format!("This replaces version {old}.\n\n"),
    };
    let text = format!(
        "{before}MarkDown will be installed for you only, in {}, with a shortcut in the Start menu.",
        place.folder.display()
    );
    let buttons = MessageButtons::OkCancelCustom(action.clone(), "Cancel".into());
    let title = format!("Install MarkDown {VERSION}");
    if !quiet
        && dialog(&title, &text).set_buttons(buttons).show()
            != MessageDialogResult::Custom(action)
    {
        return Ok(());
    }

    // Reading it, rather than copying the file, leaves behind the mark that
    // says it was downloaded.
    let program = std::env::current_exe().and_then(std::fs::read).map_err(|e| e.to_string())?;
    place.install(&program).map_err(|e| e.to_string())?;
    if quiet {
        return Ok(());
    }

    let (open, choose, close) =
        ("Open MarkDown".to_owned(), "Make it the default…".to_owned(), "Close".to_owned());
    let finished = dialog("MarkDown is installed", "");
    let answer = if place.is_default() {
        finished
            .set_description("Markdown files open with it.")
            .set_buttons(MessageButtons::OkCancelCustom(open.clone(), close))
            .show()
    } else {
        finished
            .set_description(
                "Markdown files still open with another app. Windows lets only you change that, \
                 in Settings.",
            )
            .set_buttons(MessageButtons::YesNoCancelCustom(open.clone(), choose.clone(), close))
            .show()
    };
    let started = match answer {
        MessageDialogResult::Custom(answer) if answer == open => {
            Command::new(place.program()).spawn()
        }
        MessageDialogResult::Custom(answer) if answer == choose => Command::new("explorer.exe")
            .arg("ms-settings:defaultapps?registeredAppUser=MarkDown")
            .spawn(),
        _ => return Ok(()),
    };
    started.map(drop).map_err(|e| e.to_string())
}

fn uninstall(quiet: bool) -> Result<(), String> {
    let place = place()?;
    let action = "Uninstall".to_owned();
    let text = "Your documents and settings are kept. MarkDown and its skill are removed from \
                your AI agents.";
    let buttons = MessageButtons::OkCancelCustom(action.clone(), "Cancel".into());
    if !quiet
        && dialog("Uninstall MarkDown?", text).set_buttons(buttons).show()
            != MessageDialogResult::Custom(action)
    {
        return Ok(());
    }
    // An agent's settings that cannot be changed are no reason to stay.
    if let Some(mut agents) = Places::usual() {
        agents.program = place.program();
        for agent in AGENTS {
            let _ = agents.disconnect(agent);
        }
    }
    for leftover in place.uninstall().map_err(|e| e.to_string())? {
        delete_soon(&leftover);
    }
    if !quiet {
        dialog("MarkDown is uninstalled", text).show();
    }
    Ok(())
}

/// Delete a program's file once it has ended, if that is within a minute or so. If
/// not, it is only a temporary file.
fn delete_soon(path: &Path) {
    let wait = "for /l %i in (1,1,60) do @if exist";
    let path = path.display();
    let script = format!("/d /c \"{wait} \"{path}\" (ping -n 2 127.0.0.1 >nul & del /q \"{path}\")\"");
    let _ = Command::new("cmd.exe").raw_arg(script).creation_flags(NO_WINDOW).spawn();
}
