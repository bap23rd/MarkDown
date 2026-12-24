<p align="center">
  <img src="docs/images/icon.png" width="96" alt="">
</p>

<h1 align="center">MarkDown</h1>

<p align="center">
  A small, fast Markdown editor for Windows, made for writing documents and
  working on them with AI agents.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#write">Write</a> ·
  <a href="#work-with-agents">Agents</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#licence">Licence</a>
</p>

![MarkDown showing a formatted document with a picture, a table, code and two comment threads](docs/images/editor.png)

You write on the rendered page. The raw Markdown is one keystroke away, and it
is never rewritten behind your back: open a `.md` file and save it, and it is byte
for byte what it was.

## A scratchpad that keeps up

Open it, type, close it. There is no project to set up, no account and no
telemetry.

| | |
|---|---|
| Launch to first page | about **60 ms** |
| Memory, empty document | about **23 MB** |
| Keystroke to screen | **1 to 7 ms** typical up to 100 KB, **10 to 25 ms** at 1 MB |
| Download and install size | **7 MB**, a single file |

<sub>Release build of 1.0.0 on an Intel i7-10750H laptop. Launch is measured
with the program already in Windows' file cache; the first launch after a
restart takes longer. Memory is the private working set, as Task Manager shows
it. A 1 MB document with reference-style links is at the slow end of its range.
Run `cargo run --release --example bench` to measure typing yourself.</sub>

## Write

It is Markdown, with more when you want it.

- **Edit the page as it looks**, or switch to the source (Ctrl+/), or see both
  side by side (Ctrl+\\).
- **The usual Markdown:** headings, lists, task lists, tables, quotes, code
  blocks with syntax colours, links and pictures.
- **Beyond Markdown:** text colour, highlight, underline, superscript and
  subscript, letter and line spacing, and folding sections.
- **Pictures:** paste or drop them in, drag a corner to resize, and wrap text
  around them.
- **Everyday tools:** tabs, find and replace, an outline, dark mode.

![Split view, with the Markdown source on the left and the formatted page on the right](docs/images/split.png)

### Your text stays yours

The extras are small HTML-style tags in the text, so other Markdown viewers
still show your words. When something needs plain Markdown, use **File > Export**
or **Edit > Copy as**:

- **Clean** removes the extra formatting and keeps the words.
- **Compatible** keeps what ordinary HTML can show.

### Two file types

| File | Use it for |
|---|---|
| `.md` | Plain Markdown. Pictures go in a folder beside it. |
| `.mdp` | Everything in one file: text, pictures, comments and checklist. It is an ordinary zip. |

## Work with agents

MarkDown has a built-in [MCP](https://modelcontextprotocol.io) server, so an
agent can work in the document you have open while you watch.

- **Live editing.** Changes appear as they are made and are left unsaved. **Edit
  > Undo Agent's Change** takes them back without touching your own typing.
- **Drafts.** An agent can write in its own tab and bring the result across.
- **Comments.** Select text and press Ctrl+M. You and the agent reply and
  resolve in the same threads.
- **A shared checklist.** Plan the work together; the agent ticks items off as
  it goes.
- **A skill** that teaches the agent to use all of the above well.

![Dark mode, with a checklist beside the document](docs/images/checklist.png)

### Connect one

1. Click **Agents off** in the status bar (or **View > Connect an Agent**).
2. Choose **Enable MCP** and **Install Skill** next to your agent.
3. Restart the agent, then ask it something like *"Review the document I have
   open and leave comments."*

There is one-click setup for Claude Code, the Claude app, Codex, GitHub Copilot,
Cursor, Antigravity and Gemini CLI. The Claude app takes the skill by upload. For
anything else that speaks MCP, **Copy Setup** and **Save Skill** give you what to
add by hand.

The server is off until you turn it on, and listens only on your own computer.
While it is on, any program running as you can reach it, much as it could reach
your files.

## Install

For Windows 10 or 11, 64-bit.

1. Download `MarkDown-Setup-<version>.exe` from
   [Releases](../../releases/latest).
2. Run it. It installs for you only, needs no administrator rights, and can open
   `.md` and `.mdp` files.

The installer is not code-signed yet, so Windows SmartScreen may warn you. Choose
**More info > Run anyway** if you trust where you got it.

Remove it from Windows' **Installed apps**. Your documents and settings stay.

### Build it yourself

You need [Rust](https://rustup.rs) and Microsoft's C++ build tools.

```powershell
cargo run --profile quick -- Resources/demo/Demo.md
```

```powershell
powershell -ExecutionPolicy Bypass -File release.ps1
```

The second command makes the installer in `dist/`.

## How it works

Native Rust, with no web view or browser engine inside.

```mermaid
flowchart LR
    You([You]) --> App
    Agent([Agent]) -- MCP over stdio --> Bridge["markdown.exe --mcp"]
    Bridge -- "local socket + secret" --> App
    subgraph App["MarkDown"]
        direction TB
        Core["core: text, edits, undo, parsing"]
        UI["app: layout, drawing, window"]
        UI --> Core
    end
    App --> Files[(".md / .mdp")]
```

- **The raw text is the document.** The page is a styled view of it, and an edit
  changes only the characters you edited.
- **One way to change text.** Typing, menus and agents make the same kind of
  edit, marked with who made it, which is why each can be undone separately.
- **Only what changed is redrawn**, on the processor, so there is no graphics
  card to start up.

| Job | Library |
|---|---|
| Window and input | [winit](https://github.com/rust-windowing/winit) |
| Text layout | [Parley](https://github.com/linebender/parley) |
| Drawing | [Vello CPU](https://github.com/linebender/vello), [softbuffer](https://github.com/rust-windowing/softbuffer) |
| Markdown parsing | [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) |

`crates/core` has no window code; `crates/app` is everything you see.

```powershell
cargo test --profile quick
```

## Good to know

- Windows only.
- No spellcheck, printing or screen-reader support yet.
- A picture from the web or another computer is not loaded until you say so. A
  box in its place shows the link, with buttons to load it or everything in the
  file. **View > Online Pictures** sets the rule: never, ask for every document,
  ask for every link, or always. Web pictures are fetched without cookies or
  sign-in. Pictures on your own computer just show.
- Opening a `.mdp` never runs anything in it. If it holds files MarkDown does not
  recognise, you are shown them and asked what to do. Links it came with cannot
  reach files outside it.
- Settings are in `%APPDATA%\MarkDown\settings.txt`. A `name=` line there sets
  the name on your comments.

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Keys | Action |
|---|---|
| Ctrl+N, Ctrl+O | New, open |
| Ctrl+S, Ctrl+Shift+S | Save, save as |
| Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab | Close tab, next tab, previous tab |
| Ctrl+F, Ctrl+H | Find, replace |
| Enter, Shift+Enter or F3, Shift+F3 (in find) | Next, previous match |
| Ctrl+/ | Switch between Live and Source |
| Ctrl+\\, F6 | Split view, switch halves |
| Ctrl+Shift+E | Outline |
| Ctrl+M | Comment on the selection |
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

</details>

## Licence

MarkDown is [MIT](LICENSE) licensed. The libraries built into it keep their own
licences, listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The
installer puts both beside the program.
