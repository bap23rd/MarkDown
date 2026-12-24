//! What an agent may ask of the open documents.
//!
//! An agent's edits go into the same document as the user's, under their own
//! author, so each can be undone without the other. Nothing here shows a dialog.

use std::path::{Path, PathBuf};

use markdown_core::{Author, Edit};
use serde_json::{Value, json};

use super::{Focus, Half, Shell, Tab};
use crate::file::File;
use crate::comments::{self, Comment, Thread};
use crate::package;

pub const AGENT: Author = Author(1);
const OPENABLE: [&str; 7] = ["md", "markdown", "mdown", "mkd", "mkdn", "txt", "mdp"];

type Answer = Result<Value, String>;

impl Shell {
    /// Carry out one of the tools an agent was offered. `who` signs comments.
    pub fn agent(&mut self, tool: &str, args: &Value, who: &str) -> Answer {
        match tool {
            "list_documents" => {
                let all: Vec<Value> = (0..self.tabs.len()).map(|i| self.describe(i)).collect();
                Ok(json!({ "documents": all }))
            }
            "open_document" => self.agent_open(string(args, "path")?),
            "read_document" => {
                let i = self.wanted(args)?;
                let mut answer = self.describe(i);
                let editor = &self.tabs[i].editor;
                let selected = &editor.text()[editor.selection()];
                answer["selection"] = json!(selected);
                answer["text"] = json!(editor.text());
                Ok(answer)
            }
            "edit_document" => self.agent_edit(args),
            "new_document" => Ok(self.agent_new(args)),
            "close_document" => self.agent_close(args),
            "read_checklist" => {
                let i = self.wanted(args)?;
                Ok(json!({ "items": items(&self.tabs[i]) }))
            }
            "add_checklist_items" => self.agent_add_items(args, who),
            "update_checklist_item" => self.agent_update_item(args),
            "list_comments" => {
                let i = self.wanted(args)?;
                Ok(json!({ "comments": threads(&mut self.tabs[i]) }))
            }
            "add_comment" => self.agent_comment(args, who),
            "reply_comment" => {
                let comment = Comment::new(who, string(args, "text")?);
                self.thread(args, |thread| {
                    thread.comments.push(comment);
                    true
                })?;
                Ok(json!({ "replied": true }))
            }
            "resolve_comment" => {
                let resolved = args["resolved"].as_bool().unwrap_or(true);
                self.thread(args, |thread| std::mem::replace(&mut thread.resolved, resolved) != resolved)?;
                Ok(json!({ "resolved": resolved }))
            }
            "save_document" => self.agent_save(args),
            _ => Err(format!("There is no tool called {tool}.")),
        }
    }

    /// The tab meant by `document`, or the one in front.
    fn wanted(&self, args: &Value) -> Result<usize, String> {
        match &args["document"] {
            Value::Null => Ok(self.active),
            id => {
                let found = id.as_u64().and_then(|id| self.tabs.iter().position(|t| t.id == id));
                found.ok_or_else(|| "No open document has that id. Use list_documents.".into())
            }
        }
    }

    fn describe(&mut self, i: usize) -> Value {
        let active = i == self.active;
        let tab = &mut self.tabs[i];
        let open = threads(tab).iter().filter(|t| t["resolved"] == false).count();
        let mut answer = json!({
            "document": tab.id,
            "name": tab.file.name(),
            "path": tab.file.path.as_ref().map(|p| p.display().to_string()),
            "active": active,
            "unsaved_changes": tab.is_dirty(),
            "open_comments": open,
            "checklist": { "done": tab.checklist.progress().0, "total": tab.checklist.progress().1 },
        });
        if !tab.file.unknown.is_empty() {
            answer["unrecognised_files"] = json!(tab.file.unknown);
        }
        answer
    }

    fn agent_open(&mut self, path: &str) -> Answer {
        let path = Path::new(path);
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !path.is_absolute() || !OPENABLE.contains(&kind.as_str()) {
            return Err("Give the full path of a Markdown, text or .mdp file.".into());
        }
        self.open(path).map_err(|e| format!("Could not open it: {e}"))?;
        Ok(self.describe(self.active))
    }

    fn agent_edit(&mut self, args: &Value) -> Answer {
        let i = self.wanted(args)?;
        let mut text = self.tabs[i].editor.text().to_owned();
        let mut edits = vec![];
        let none = vec![];
        for (n, change) in args["edits"].as_array().unwrap_or(&none).iter().enumerate() {
            let (old, new) = (string(change, "old_text")?, string(change, "new_text")?);
            let at = only(&text, old).map_err(|e| format!("Edit {}: {e}", n + 1))?;
            let edit = Edit::new(at..at + old.len(), new.replace("\r\n", "\n"));
            text.replace_range(edit.range.clone(), &edit.insert);
            edits.push(edit);
        }
        if let Some(more) = args["append"].as_str().filter(|m| !m.is_empty()) {
            let gap = match text.as_str() {
                "" => "",
                t if t.ends_with("\n\n") => "",
                t if t.ends_with('\n') => "\n",
                _ => "\n\n",
            };
            edits.push(Edit::new(text.len()..text.len(), format!("{gap}{more}")));
        }
        if edits.is_empty() {
            return Err("Give edits, or text to append.".into());
        }
        let count = edits.len();
        self.apply_agent(i, edits);
        Ok(json!({ "applied": count, "saved": false }))
    }

    /// Put an agent's edits in without disturbing what the user is doing.
    fn apply_agent(&mut self, i: usize, edits: Vec<Edit>) {
        if i == self.active {
            self.close_popup(false);
            (self.picture, self.resize) = (None, None);
        }
        let before = self.tabs[i].editor.doc.revision();
        let draft = self.panel.draft_range(i, before);
        self.tabs[i].editor.apply_as(AGENT, &edits);
        // Still only the agent's work, if it was until now.
        let tab = &mut self.tabs[i];
        if tab.draft == Some(before) {
            tab.draft = Some(tab.editor.doc.revision());
        }
        // A comment being written stays on the words it was about.
        if let Some(range) = draft {
            let moved = |p: usize, after| edits.iter().fold(p, |p, e| e.map(p, after));
            let range = moved(range.start, true)..moved(range.end, false);
            let revision = self.tabs[i].editor.doc.revision();
            self.panel.move_draft(range, revision);
        }
        if let Some(find) = &mut self.find {
            find.message = None;
        }
    }

    fn agent_comment(&mut self, args: &Value, who: &str) -> Answer {
        let i = self.wanted(args)?;
        let comment = Comment::new(who, string(args, "text")?);
        let tab = &mut self.tabs[i];
        let quote = string(args, "quote")?;
        let at = only(tab.editor.text(), quote).map_err(|e| format!("quote: {e}"))?;
        let taken = tab.editor.comment_marks().into_iter().map(|m| m.id);
        let kept = tab.comments.threads.iter().map(|t| t.id);
        let id = taken.chain(kept).max().unwrap_or(0) + 1;
        let edits = tab.editor.comment_edits(id, at..at + quote.len());
        if edits.is_empty() {
            return Err("That text cannot be commented on, as code cannot.".into());
        }
        tab.comments.threads.push(Thread::new(id, comment));
        tab.comments.unsaved = true;
        self.apply_agent(i, edits);
        if !self.panel.open {
            self.show_side(Half::Comments);
        }
        self.open_panel(true);
        let package = self.tabs[i].file.path.as_deref().is_some_and(package::is_package);
        let note = (!package).then_some("Comments are only kept if it is saved as a .mdp file.");
        Ok(json!({ "comment": id, "note": note }))
    }

    /// A tab to draft in, leaving the user where they are.
    fn agent_new(&mut self, args: &Value) -> Value {
        let front = self.tabs[self.active].id;
        self.add_tab(String::new(), File::default());
        let made = self.active;
        self.tabs[made].draft = Some(self.tabs[made].editor.doc.revision());
        if let Some(text) = args["text"].as_str().filter(|t| !t.is_empty()) {
            let edit = Edit::new(0..0, text.replace("\r\n", "\n"));
            self.apply_agent(made, vec![edit]);
        }
        self.active = self.tabs.iter().position(|t| t.id == front).unwrap_or(made);
        self.arrange();
        self.describe(made)
    }

    /// Only a draft of the agent's own, that nothing would be lost with.
    fn agent_close(&mut self, args: &Value) -> Answer {
        if args["document"].is_null() {
            return Err("Say which draft, by its number.".into());
        }
        let i = self.wanted(args)?;
        let tab = &self.tabs[i];
        let untouched = tab.draft == Some(tab.editor.doc.revision())
            && tab.file.path.is_none()
            && tab.comments.threads.is_empty()
            && tab.checklist.items.is_empty();
        if !untouched {
            return Err("Only a draft made with new_document, not saved and not touched by the \
                        user, can be closed. Leave it for them."
                .into());
        }
        self.close_tab(i);
        Ok(json!({ "closed": true }))
    }

    fn agent_add_items(&mut self, args: &Value, who: &str) -> Answer {
        let i = self.wanted(args)?;
        let texts: Vec<&str> = args["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str().map(str::trim).filter(|t| !t.is_empty()))
            .collect();
        if texts.is_empty() {
            return Err("Give items, a list of what to add.".into());
        }
        let list = &mut self.tabs[i].checklist;
        let added: Vec<u32> = texts.into_iter().map(|t| list.add(t, who)).collect();
        if !self.panel.open {
            self.show_side(Half::Checklist);
            self.open_panel(true);
        }
        let path = self.tabs[i].file.path.as_deref();
        let note = (!path.is_some_and(package::is_package))
            .then_some("A checklist is only kept if it is saved as a .mdp file.");
        Ok(json!({ "added": added, "note": note }))
    }

    fn agent_update_item(&mut self, args: &Value) -> Answer {
        let i = self.wanted(args)?;
        let id = args["item"].as_u64().and_then(|n| u32::try_from(n).ok());
        let id = id.ok_or("Say which item, by its number.")?;
        let list = &mut self.tabs[i].checklist;
        let missing = "There is no such item. Use read_checklist.";
        if args["remove"] == true {
            list.remove(id).ok_or(missing)?;
            return Ok(json!({ "removed": true }));
        }
        let text = args["text"].as_str().map(str::trim).filter(|t| !t.is_empty());
        let done = args["done"].as_bool();
        if text.is_none() && done.is_none() {
            return Err("Give done, text or remove.".into());
        }
        let item = list.item(id).ok_or(missing)?;
        if let Some(text) = text {
            item.text = text.to_owned();
        }
        item.done = done.unwrap_or(item.done);
        list.unsaved = true;
        Ok(json!({ "updated": true }))
    }

    /// Change a thread that is there to be seen.
    fn thread(&mut self, args: &Value, change: impl FnOnce(&mut Thread) -> bool) -> Result<(), String> {
        let i = self.wanted(args)?;
        let id = args["comment"].as_u64().ok_or("Say which comment, by its number.")?;
        let tab = &mut self.tabs[i];
        let marked = tab.editor.comment_ids();
        let found = tab.comments.threads.iter_mut();
        let thread = found
            .filter(|t| marked.contains(&t.id))
            .find(|t| u64::from(t.id) == id)
            .ok_or("There is no such comment. Use list_comments.")?;
        tab.comments.unsaved |= change(thread);
        Ok(())
    }

    fn agent_save(&mut self, args: &Value) -> Answer {
        let i = self.wanted(args)?;
        let own = self.tabs[i].file.path.clone();
        let path = match args["path"].as_str().filter(|p| !p.is_empty()) {
            Some(path) => new_file(path, own.as_deref())?,
            None => own.ok_or(
                "It has no file yet. Give `path`: the full path to save it as, ending .md or .mdp.",
            )?,
        };
        let front = std::mem::replace(&mut self.active, i);
        let lost = !package::is_package(&path) && self.has_extras();
        let saved = if lost {
            Err("Plain Markdown cannot keep comments or a checklist. Give a `path` ending .mdp.".into())
        } else if self.overwrites_changes(&path) {
            Err("Something else changed the file since it was opened, so it was not saved. Tell \
                 the user; do not overwrite it."
                .into())
        } else {
            self.save(path.clone()).map_err(|e| format!("Could not save: {e}"))
        };
        self.active = front;
        if self.focus == Focus::Comment {
            self.focus = Focus::Page;
        }
        saved.map(|()| json!({ "saved": true, "path": path.display().to_string() }))
    }
}

/// Where an agent asks to save: a full path to a document, which is not some
/// other file already there.
fn new_file(path: &str, own: Option<&Path>) -> Result<PathBuf, String> {
    let path = Path::new(path);
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !path.is_absolute() || !OPENABLE.contains(&kind.as_str()) {
        return Err("Give the full path of a file ending .md or .mdp.".into());
    }
    if own.is_some_and(|own| super::same_path(own, path)) {
        return Ok(path.to_owned());
    }
    if path.exists() {
        return Err("A file is already there. Choose another name.".into());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("Could not make that folder: {e}"))?;
    }
    Ok(path.to_owned())
}

fn items(tab: &Tab) -> Vec<Value> {
    let item = |i: &crate::checklist::Item| {
        json!({ "item": i.id, "text": i.text, "done": i.done, "added_by": i.by })
    };
    tab.checklist.items.iter().map(item).collect()
}

/// The threads whose marks are in the text, with what they are about.
fn threads(tab: &mut Tab) -> Vec<Value> {
    let marks = tab.editor.comment_marks();
    let text = tab.editor.text();
    let mut seen = vec![];
    let mut found = vec![];
    for mark in &marks {
        if seen.contains(&mark.id) {
            continue;
        }
        seen.push(mark.id);
        let Some(thread) = tab.comments.threads.iter().find(|t| t.id == mark.id) else { continue };
        let quote: Vec<String> = marks
            .iter()
            .filter(|m| m.id == mark.id)
            .map(|m| comments::strip(&text[m.inner.clone()], |_| false))
            .collect();
        let said = |c: &Comment| {
            json!({ "author": c.author, "text": c.text, "when": comments::ago(c.at) })
        };
        found.push(json!({
            "comment": thread.id,
            "quote": quote.join(" "),
            "resolved": thread.resolved,
            "messages": thread.comments.iter().map(said).collect::<Vec<_>>(),
        }));
    }
    found
}

/// Where `part` is in `text`, if it is there exactly once.
fn only(text: &str, part: &str) -> Result<usize, String> {
    if part.is_empty() {
        return Err("the text to find is empty.".into());
    }
    let mut found = text.match_indices(part);
    match (found.next(), found.next()) {
        (Some((at, _)), None) => Ok(at),
        (None, _) => Err("that text is not in the document. Read it again.".into()),
        _ => Err("that text is there more than once. Give more of what surrounds it.".into()),
    }
}

fn string<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name].as_str().filter(|s| name == "new_text" || !s.is_empty()).ok_or_else(|| format!("{name} is missing."))
}
