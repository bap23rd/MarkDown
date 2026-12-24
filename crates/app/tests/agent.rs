//! An agent working on open documents: the tools, and the way to them.

use std::sync::Arc;
use std::sync::mpsc::channel;

use markdown::remote::{self, Server};
use markdown::settings::Settings;
use markdown::shell::{Command, Shell};
use markdown::{mcp, paint::Painter};
use serde_json::{Value, json};

fn shell(text: &str) -> Shell {
    let mut shell = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
    shell.resize(1000.0, 700.0);
    shell.insert(text);
    shell
}

fn ask(shell: &mut Shell, tool: &str, args: Value) -> Result<Value, String> {
    shell.agent(tool, &args, "Claude")
}

#[test]
fn edits_are_one_step_of_their_own() {
    let mut s = shell("one two three");
    s.editor().doc.seal();
    s.insert(" four");
    let edits = json!([
        { "old_text": "one", "new_text": "1" },
        { "old_text": "three", "new_text": "3" },
    ]);
    ask(&mut s, "edit_document", json!({ "edits": edits, "append": "The end." })).unwrap();
    assert_eq!(s.editor().text(), "1 two 3 four\n\nThe end.");
    // The user's undo takes back only their own typing.
    s.run(Command::Undo);
    assert_eq!(s.editor().text(), "1 two 3\n\nThe end.");
    s.run(Command::Redo);
    s.run(Command::UndoAgent);
    assert_eq!(s.editor().text(), "one two three four");
}

#[test]
fn an_edit_that_cannot_all_be_made_is_not_made() {
    let mut s = shell("a b a");
    for edits in [
        json!([{ "old_text": "a", "new_text": "x" }]),
        json!([{ "old_text": "b", "new_text": "x" }, { "old_text": "zz", "new_text": "y" }]),
    ] {
        assert!(ask(&mut s, "edit_document", json!({ "edits": edits })).is_err());
        assert_eq!(s.editor().text(), "a b a");
    }
    assert!(ask(&mut s, "read_document", json!({ "document": 999_999 })).is_err());
    assert!(ask(&mut s, "open_document", json!({ "path": "notes.exe" })).is_err());
}

#[test]
fn the_cursor_stays_on_its_words() {
    let mut s = shell("start end");
    s.editor().select(6, 9);
    let edits = json!([{ "old_text": "start", "new_text": "a longer start" }]);
    ask(&mut s, "edit_document", json!({ "edits": edits })).unwrap();
    assert_eq!(s.editor().selected_text(), "end");
    let read = ask(&mut s, "read_document", json!({})).unwrap();
    assert_eq!(read["selection"], "end");
    assert_eq!(read["unsaved_changes"], true);
}

#[test]
fn comments_are_added_answered_and_resolved() {
    let mut s = shell("one **two** three");
    let added = ask(&mut s, "add_comment", json!({ "quote": "two", "text": "why?" })).unwrap();
    assert_eq!(added["comment"], 1);
    assert!(added["note"].is_string(), "it has no .mdp yet");
    ask(&mut s, "reply_comment", json!({ "comment": 1, "text": "because" })).unwrap();
    ask(&mut s, "resolve_comment", json!({ "comment": 1 })).unwrap();
    let listed = ask(&mut s, "list_comments", json!({})).unwrap();
    let thread = &listed["comments"][0];
    assert_eq!((&thread["quote"], &thread["resolved"]), (&json!("**two**"), &json!(true)));
    assert_eq!(thread["messages"][1]["text"], "because");
    assert_eq!(thread["messages"][0]["author"], "Claude");
    assert!(ask(&mut s, "reply_comment", json!({ "comment": 7, "text": "?" })).is_err());
    s.draw(&mut Painter::new(1000, 700));
}

#[test]
fn an_agent_reaches_the_app_only_with_the_secret() {
    let folder = std::env::temp_dir().join(format!("markdown-agent-{}", std::process::id()));
    let off = remote::call(&folder, "list_documents", &json!({}), "Claude").unwrap_err();
    assert!(off.contains("Allow Agents"), "{off}");

    let (send, requests) = channel();
    let server = Server::start(&folder, move |request| send.send(request).unwrap()).unwrap();
    // The app, on its own thread.
    let app = std::thread::spawn(move || {
        let mut s = shell("hello");
        for request in requests {
            request.serve(|tool, args, who| s.agent(tool, args, who));
        }
    });

    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_document","arguments":{}}}"#,
    ];
    let mut out = vec![];
    mcp::serve(&folder, lines.join("\n").as_bytes(), &mut out).unwrap();
    let replies: Vec<Value> =
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(replies.len(), 3, "a notification gets no answer");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 14);
    assert!(replies[2]["result"]["content"][0]["text"].as_str().unwrap().contains("hello"));

    let found = folder.join("agent.json");
    let real = std::fs::read_to_string(&found).unwrap();
    let mut wrong: Value = serde_json::from_str(&real).unwrap();
    wrong["token"] = json!("guess");
    std::fs::write(&found, wrong.to_string()).unwrap();
    assert!(remote::call(&folder, "list_documents", &json!({}), "x").is_err());
    std::fs::write(&found, real).unwrap();

    drop(server);
    assert!(!found.exists());
    assert!(remote::call(&folder, "list_documents", &json!({}), "x").is_err());
    let _ = std::fs::remove_dir_all(&folder);
    drop(app);
}

#[test]
fn a_new_document_is_saved_where_the_agent_says() {
    let folder = std::env::temp_dir().join(format!("markdown-agent-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut s = shell("hello");
    assert!(ask(&mut s, "save_document", json!({})).unwrap_err().contains("path"));
    assert!(ask(&mut s, "save_document", json!({ "path": "relative.md" })).is_err());
    ask(&mut s, "add_comment", json!({ "quote": "hello", "text": "hi" })).unwrap();
    let plain = folder.join("new/note.md");
    assert!(ask(&mut s, "save_document", json!({ "path": plain })).unwrap_err().contains(".mdp"));
    let package = folder.join("new/note.mdp");
    ask(&mut s, "save_document", json!({ "path": package })).unwrap();
    assert!(package.is_file() && !s.tab().is_dirty());
    ask(&mut s, "save_document", json!({})).unwrap();

    // Another file is never written over.
    let other = folder.join("other.md");
    std::fs::write(&other, "keep").unwrap();
    assert!(ask(&mut s, "save_document", json!({ "path": other })).is_err());
    assert_eq!(std::fs::read_to_string(other).unwrap(), "keep");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_package_takes_in_pictures_added_after_it_was_saved() {
    let folder = std::env::temp_dir().join(format!("markdown-agent-pack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let picture = folder.join("dot.png");
    image::RgbaImage::new(1, 1).save_with_format(&picture, image::ImageFormat::Png).unwrap();
    let mut s = shell("hello");
    let package = folder.join("a.mdp");
    ask(&mut s, "save_document", json!({ "path": package })).unwrap();
    let link = picture.display().to_string().replace('\\', "/");
    ask(&mut s, "edit_document", json!({ "append": format!("![d]({link})") })).unwrap();
    ask(&mut s, "save_document", json!({})).unwrap();
    assert!(s.editor().text().contains("](assets/dot.png)"), "{}", s.editor().text());
    assert!(!s.tab().is_dirty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_file_changed_elsewhere_is_noticed_before_it_is_replaced() {
    let folder = std::env::temp_dir().join(format!("markdown-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["a.md", "a.mdp"] {
        let path = folder.join(name);
        let mut s = shell("hello");
        s.save(path.clone()).unwrap();
        assert!(!s.overwrites_changes(&path), "{name}: our own save");
        // Rewritten with the same contents is no change.
        std::fs::write(&path, std::fs::read(&path).unwrap()).unwrap();
        assert!(!s.overwrites_changes(&path));
        std::fs::write(&path, "theirs").unwrap();
        assert!(s.overwrites_changes(&path), "{name}");
        assert!(!s.overwrites_changes(&folder.join("other.md")));
        let refused = ask(&mut s, "save_document", json!({})).unwrap_err();
        assert!(refused.contains("not saved"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs");
        // Saving anyway, as the user may, settles it.
        s.save(path.clone()).unwrap();
        assert!(!s.overwrites_changes(&path));
        std::fs::remove_file(&path).unwrap();
        assert!(!s.overwrites_changes(&path));
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_draft_is_written_aside_and_closed_only_if_untouched() {
    let mut s = shell("the main document");
    let made = ask(&mut s, "new_document", json!({ "text": "rough" })).unwrap();
    let draft = made["document"].as_u64().unwrap();
    assert_eq!(s.editor().text(), "the main document", "the user is not moved");
    ask(&mut s, "edit_document", json!({ "document": draft, "append": "notes" })).unwrap();
    let read = ask(&mut s, "read_document", json!({ "document": draft })).unwrap();
    assert_eq!(read["text"], "rough\n\nnotes");
    assert!(ask(&mut s, "close_document", json!({})).is_err());
    ask(&mut s, "close_document", json!({ "document": draft })).unwrap();
    assert_eq!(s.tabs.len(), 1);

    // Once the user has typed in it, it is theirs.
    let made = ask(&mut s, "new_document", json!({})).unwrap();
    let draft = made["document"].clone();
    s.show_tab(1);
    s.insert("mine");
    ask(&mut s, "edit_document", json!({ "document": draft, "append": "more" })).unwrap();
    assert!(ask(&mut s, "close_document", json!({ "document": draft })).is_err());
    // As are the user's own documents, always.
    s.show_tab(0);
    let own = ask(&mut s, "read_document", json!({})).unwrap()["document"].clone();
    assert!(ask(&mut s, "close_document", json!({ "document": own })).is_err());
}

#[test]
fn a_checklist_is_shared_and_kept_in_the_package() {
    let folder = std::env::temp_dir().join(format!("markdown-checklist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut s = shell("plan");
    let added = ask(&mut s, "add_checklist_items", json!({ "items": ["one", "two", " "] })).unwrap();
    assert_eq!(added["added"], json!([1, 2]));
    assert!(added["note"].is_string());
    ask(&mut s, "update_checklist_item", json!({ "item": 1, "done": true })).unwrap();
    ask(&mut s, "update_checklist_item", json!({ "item": 2, "text": "second" })).unwrap();
    assert!(ask(&mut s, "update_checklist_item", json!({ "item": 9, "done": true })).is_err());
    assert_eq!(ask(&mut s, "read_document", json!({})).unwrap()["checklist"]["done"], 1);
    assert_eq!(s.editor().text(), "plan", "it is not part of the text");

    let plain = folder.join("a.md");
    assert!(ask(&mut s, "save_document", json!({ "path": plain })).is_err());
    let package = folder.join("a.mdp");
    ask(&mut s, "save_document", json!({ "path": package })).unwrap();
    assert!(!s.tab().is_dirty());

    let mut again = shell("");
    again.open(&package).unwrap();
    let read = ask(&mut again, "read_checklist", json!({})).unwrap();
    assert_eq!(read["items"][0]["done"], true);
    assert_eq!(read["items"][1]["text"], "second");
    assert_eq!(read["items"][1]["added_by"], "Claude");
    ask(&mut again, "update_checklist_item", json!({ "item": 1, "remove": true })).unwrap();
    ask(&mut again, "update_checklist_item", json!({ "item": 2, "remove": true })).unwrap();
    assert!(again.tab().is_dirty());
    ask(&mut again, "save_document", json!({})).unwrap();
    let mut last = shell("");
    last.open(&package).unwrap();
    assert!(last.tab().checklist.items.is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_checklist_is_worked_with_the_mouse_and_keys() {
    use markdown::shell::{Half, Target};
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let mut s = shell("page");
    let mut painter = Painter::new(1000, 700);
    let mut click = |s: &mut Shell, target| {
        s.draw(&mut painter);
        let places = (0..700).step_by(2).flat_map(|y| (0..1000).step_by(2).map(move |x| (x, y)));
        let (x, y) = places
            .map(|(x, y)| (x as f32, y as f32))
            .find(|&(x, y)| s.target(x, y) == Some(target))
            .unwrap_or_else(|| panic!("{target:?} is not on screen"));
        s.mouse_moved(x, y);
        s.mouse_down(false);
        s.mouse_up();
    };
    let press = |s: &mut Shell, key: NamedKey| {
        s.key(&Key::Named(key), None, ModifiersState::empty());
    };
    let kind = |s: &mut Shell, words: &str| {
        for c in words.chars() {
            let c = c.to_string();
            s.key(&Key::Character(c.as_str().into()), Some(&c), ModifiersState::empty());
        }
    };
    // Both buttons are there with the panel shut.
    click(&mut s, Target::Tool(Command::Checklist));
    click(&mut s, Target::ItemField);
    kind(&mut s, "milk");
    press(&mut s, NamedKey::Enter);
    kind(&mut s, "eggs");
    press(&mut s, NamedKey::Enter);
    assert_eq!(s.tab().checklist.progress(), (0, 2));
    click(&mut s, Target::TickItem(1));
    assert_eq!(s.tab().checklist.progress(), (1, 2));
    // A change is kept by clicking away.
    click(&mut s, Target::EditItem(2));
    kind(&mut s, "bread");
    click(&mut s, Target::Side(Half::Comments));
    assert_eq!(s.tab().checklist.items[1].text, "bread");
    click(&mut s, Target::Tool(Command::Checklist));
    click(&mut s, Target::EditItem(2));
    press(&mut s, NamedKey::Escape);
    click(&mut s, Target::RemoveItem(2));
    assert_eq!(s.tab().checklist.items.len(), 1);
    click(&mut s, Target::PutItemBack);
    assert_eq!(s.tab().checklist.items[1].text, "bread");
    assert_eq!(s.editor().text(), "page", "nothing typed reached the page");
    click(&mut s, Target::Tool(Command::Checklist));
    s.draw(&mut Painter::new(1000, 700));
}

#[test]
fn the_panel_boxes_and_crosses_can_be_reached() {
    use markdown::shell::Target;

    let mut s = shell("page");
    let mut painter = Painter::new(1000, 700);
    s.run(Command::Checklist);
    ask(&mut s, "add_checklist_items", json!({ "items": ["one"] })).unwrap();
    let mut find = |s: &mut Shell, target| {
        s.draw(&mut painter);
        let places = (0..700).step_by(2).flat_map(|y| (0..1000).step_by(2).map(move |x| (x, y)));
        places.map(|(x, y)| (x as f32, y as f32)).find(|&(x, y)| s.target(x, y) == Some(target))
    };
    // Slide from the words to the right edge, as a hand does.
    let (x, y) = find(&mut s, Target::EditItem(1)).unwrap();
    let mut reached = false;
    for step in (x as u32..1000).step_by(3) {
        s.mouse_moved(step as f32, y + 8.0);
        s.draw(&mut Painter::new(1000, 700));
        reached |= s.target(step as f32, y + 8.0) == Some(Target::RemoveItem(1));
    }
    assert!(reached);

    let (x, y) = find(&mut s, Target::ItemField).unwrap();
    s.mouse_moved(x + 4.0, y + 4.0);
    assert!(s.over_text());
    s.mouse_down(false);
    s.mouse_up();
    s.insert("two");
    let (x, y) = find(&mut s, Target::SendItem).unwrap();
    s.mouse_moved(x, y);
    s.mouse_down(false);
    s.mouse_up();
    assert_eq!(s.tab().checklist.items[1].text, "two");

    s.editor().select(0, 4);
    s.run(Command::AddComment);
    let (x, y) = find(&mut s, Target::CommentField).unwrap();
    s.mouse_moved(x + 4.0, y + 4.0);
    assert!(s.over_text() && !s.over_control());
    s.insert("why");
    let (x, y) = find(&mut s, Target::PostComment).unwrap();
    s.mouse_moved(x, y);
    s.mouse_down(false);
    s.mouse_up();
    assert_eq!(s.tab().comments.threads.len(), 1);
}
