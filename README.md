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

## Check it

```powershell
cargo test --profile quick
```

```powershell
cargo run --release --example bench
```

Paste or drop a picture to add it. It is stored beside the document, in
`Notes.assets` for `Notes.md`.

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
| Ctrl+Shift+E | Outline |
| Ctrl+Shift+L | Dark mode |
| Alt+F, Alt+E, Alt+V | Open a menu |
| Ctrl+B, Ctrl+I | Bold, italic |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Shift+Enter | Line break within a paragraph |
| Tab, Shift+Tab | Next or previous table cell; nest or un-nest a list item |
