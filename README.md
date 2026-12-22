# MarkDown

A light, native Markdown editor for Windows. You edit the rendered page; the
raw source is always one keystroke away and is never rewritten behind your back.

This is a rebuild in progress. See [Resources/Plan.md](Resources/Plan.md) for
the design and stages, and [Resources/TechStack.md](Resources/TechStack.md) for
the libraries. The previous Tauri version is in `old/`.

## Run it

Needs [Rust](https://rustup.rs) and Microsoft's C++ build tools.

```powershell
cargo run --profile quick -- Resources/demo/Demo.md
```

Build the fastest version, at `target/release/markdown.exe`:

```powershell
cargo build --release
```

Build the installer, at `dist/MarkDown-Setup-0.5.1.exe`:

```powershell
powershell -ExecutionPolicy Bypass -File release.ps1
```

The installer is the same program under another name. It installs for the
current user only, in `%LOCALAPPDATA%\MarkDown`, replacing version 0.2 if that is
there. Remove it from Windows' Installed apps; documents and settings stay.

## Check it

```powershell
cargo test --profile quick
```

```powershell
cargo run --release --example bench
```

Paste or drop a picture to add it. It is stored beside the document, in
`Notes.assets` for `Notes.md`, or inside the file for `.mdp`. Point at a picture
to drag its corner to a new size, or to put text beside it.

Live view never shows the characters that style the text; Source view does.
Click the box above a block of code to name its language, and right-click for
the ways to copy.

## Comments

Select some text and press Ctrl+M, or right-click and choose Comment. Reply,
resolve and delete from the panel beside the page (Ctrl+Shift+C shows and
hides it). The text only marks what a comment is about; the threads are kept in
the `.mdp` file, so a plain `.md` file is offered a `.mdp` when you save.
Comments carry your Windows user name, or the `name=` line in
`%APPDATA%\MarkDown\settings.txt`.

## Comments and the checklist

The **Comments** and **Checklist** buttons at the right of the tab bar open the
panel beside the page (Ctrl+Shift+C, Ctrl+Shift+P). The checklist is for things
to do about a document, kept apart from its text: type and press Enter to add,
click an item to reword it, and tick it when done. Both are saved only in
`.mdp` files.

## Agents

An agent such as Claude Code can read, edit and comment on the documents you
have open. Click **Agents off** in the status bar, or View > Connect an Agent:

- **Enable MCP** adds MarkDown to that agent's settings and allows agents
  whenever MarkDown is open. Restart the agent afterwards. A copy of the file as
  it was is kept beside it, ending `.before-markdown`.
- **Install Skill** puts the instructions where the agent looks for them. The
  Claude app takes skills only by upload: save the .zip and add it there.
- For any other agent, **Copy Setup** and **Save Skill** give you both to add by
  hand.

Claude Code, Claude Chat, Codex, GitHub Copilot, Cursor, Antigravity and Gemini
CLI are listed; the i beside each says what it is and why it was found. Changes show as they are made and are left unsaved; Edit > Undo Agent's
Change takes them back without touching your own typing.

The app listens only on this computer, and only while agents are allowed. Any
program running as you can then reach it, as it could reach your files.

Uninstalling MarkDown takes its entry and skill out of your agents again.

## Beyond Markdown

The toolbar adds text colour, highlight, underline, superscript, subscript,
letter and line spacing, line breaks and dropdown blocks. Each is written into
the text as a small tag, listed in [the plan](Resources/Plan.md#extended-tags).

Save as `.mdp` to keep the text and its pictures together in one file.

If something else has changed a file since you opened it, saving asks before
replacing it.

Pictures at web addresses are downloaded and shown, without cookies or sign-in.
Untick View > Internet Access to stop that.

To hand a document to something that only reads Markdown, use **File, Export**
or **Edit, Copy as**. *Clean* removes the extended formatting and keeps the
words. *Compatible* keeps what ordinary HTML can show.

Settings and recent files are kept in `%APPDATA%\MarkDown\settings.txt`, and
pictures pasted into a document that has not been saved yet in `Pasted images`
next to it.

## Keys

| Keys | Action |
|---|---|
| Ctrl+N, Ctrl+O | New, open |
| Ctrl+S, Ctrl+Shift+S | Save, save as |
| Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab | Close tab, next tab, previous tab |
| Ctrl+F, Ctrl+H | Find, replace |
| Enter, Shift+Enter or F3, Shift+F3 | Next, previous match |
| Ctrl+/ | Switch between Live and Source |
| Ctrl+\\, F6 | Split view, switch halves |
| Ctrl+Shift+E | Outline |
| Ctrl+Shift+C, Ctrl+Shift+P | Comments, checklist |
| Ctrl+Shift+L | Dark mode |
| Alt+F, Alt+E, Alt+O, Alt+V | Open a menu |
| Ctrl+B, Ctrl+I, Ctrl+U | Bold, italic, underline |
| Ctrl+E, Ctrl+Shift+X | Code, strikethrough |
| Ctrl+1 to Ctrl+3, Ctrl+0 | Headings, plain text |
| Ctrl+Shift+U, Ctrl+Shift+O, Ctrl+Shift+T | Bulleted, numbered, task list |
| Ctrl+Shift+Q, Ctrl+Shift+K | Quote, code block |
| Ctrl+K, Ctrl+T | Link, table |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Shift+Enter | Line break within a paragraph |
| Tab, Shift+Tab | Next or previous table cell; nest or un-nest a list item |
