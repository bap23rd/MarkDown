//! The Model Context Protocol over standard input and output, passing each tool
//! call on to the running app. One JSON message to a line.

use std::io::{BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::remote;

const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Serve until the input ends.
pub fn serve(folder: &Path, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut who = "Agent".to_owned();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => answer(folder, &message, &mut who),
            Err(_) => Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": "Not JSON" },
            })),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// What to say back; nothing for a notification.
fn answer(folder: &Path, message: &Value, who: &mut String) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str()? {
        "initialize" => {
            let client = &params["clientInfo"];
            if let Some(name) = client["title"].as_str().or(client["name"].as_str()) {
                // Names such as "claude-code" read oddly beside a comment.
                let claude = name.to_lowercase().contains("claude");
                *who = if claude { "Claude".into() } else { name.to_owned() };
            }
            let asked = params["protocolVersion"].as_str();
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "markdown", "version": env!("CARGO_PKG_VERSION") },
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let (text, failed) =
                match remote::call(folder, name, &params["arguments"], who) {
                    Ok(value) => (value.to_string(), false),
                    Err(error) => (error, true),
                };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => {
            let error = json!({ "code": -32601, "message": "No such method" });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tools() -> Value {
    let document = json!({
        "type": "integer",
        "description": "Id from list_documents. Leave out for the document in front.",
    });
    let comment = json!({ "type": "integer", "description": "Number from list_comments." });
    let words = |about: &str| json!({ "type": "string", "description": about });
    let tool = |name: &str, about: &str, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": about,
            "inputSchema": { "type": "object", "properties": properties, "required": required },
        })
    };
    json!([
        tool("list_documents", "The documents open in MarkDown.", json!({}), &[]),
        tool(
            "open_document",
            "Open a Markdown or .mdp file in MarkDown.",
            json!({ "path": words("Full path of the file.") }),
            &["path"],
        ),
        tool(
            "read_document",
            "The Markdown source of an open document, including unsaved changes, and \
             what the user has selected.",
            json!({ "document": document }),
            &[],
        ),
        tool(
            "edit_document",
            "Change an open document. Each old_text must appear exactly once. All the edits \
             are made together or not at all, show at once, and are left unsaved.",
            json!({
                "document": document,
                "edits": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "old_text": words("Source text to replace."),
                            "new_text": words("What to put there."),
                        },
                        "required": ["old_text", "new_text"],
                    },
                },
                "append": words("Markdown to add at the end, as its own paragraph. Use this to fill an empty document."),
            }),
            &[],
        ),
        tool(
            "new_document",
            "Open a new, unsaved document to draft in. The user stays on the one they were \
             reading; use the number returned.",
            json!({ "text": words("Markdown to start it with.") }),
            &[],
        ),
        tool(
            "close_document",
            "Close a draft made with new_document, once its content is where it belongs. \
             Refused if the user has touched it.",
            json!({ "document": document }),
            &["document"],
        ),
        tool(
            "read_checklist",
            "The checklist beside a document: things to do, shared with the user.",
            json!({ "document": document }),
            &[],
        ),
        tool(
            "add_checklist_items",
            "Add to a document's checklist. It is not part of the text.",
            json!({
                "document": document,
                "items": { "type": "array", "items": { "type": "string" } },
            }),
            &["items"],
        ),
        tool(
            "update_checklist_item",
            "Tick, reword or remove a checklist item.",
            json!({
                "document": document,
                "item": { "type": "integer", "description": "Its number." },
                "done": { "type": "boolean", "description": "False unticks it." },
                "text": words("New wording."),
                "remove": { "type": "boolean" },
            }),
            &["item"],
        ),
        tool(
            "list_comments",
            "The comment threads of a document.",
            json!({ "document": document }),
            &[],
        ),
        tool(
            "add_comment",
            "Comment on a stretch of the document.",
            json!({
                "document": document,
                "quote": words("Source text to comment on, appearing exactly once."),
                "text": words("The comment."),
            }),
            &["quote", "text"],
        ),
        tool(
            "reply_comment",
            "Reply in a comment thread.",
            json!({ "document": document, "comment": comment, "text": words("The reply.") }),
            &["comment", "text"],
        ),
        tool(
            "resolve_comment",
            "Mark a thread resolved, or reopen it.",
            json!({
                "document": document,
                "comment": comment,
                "resolved": { "type": "boolean", "description": "False reopens it." },
            }),
            &["comment"],
        ),
        tool(
            "save_document",
            "Save a document, including the user's own unsaved changes. Only when the user asks. \
             A new document has no file yet, so give path. Never replaces another file.",
            json!({
                "document": document,
                "path": words("Full path to save as, ending .md or .mdp. Omit to save to its own file."),
            }),
            &[],
        ),
    ])
}
