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
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 9);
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
    std::fs::write(&picture, b"png").unwrap();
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
