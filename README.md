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

## Keys

| Keys | Action |
|---|---|
| Ctrl+O, Ctrl+S, Ctrl+Shift+S | Open, save, save as |
| Ctrl+/ | Switch between Live and Source |
| Ctrl+B, Ctrl+I | Bold, italic |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Shift+Enter | Line break within a paragraph |
| Tab, Shift+Tab | Next or previous table cell; nest or un-nest a list item |
