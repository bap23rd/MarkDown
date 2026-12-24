---
name: markdown-editor
description: Read, write, format and comment on documents in the MarkDown editor through its `markdown` MCP server, and make full use of its .mdp format (colour, highlight, spacing, wrapped and resized images, folding blocks, comment threads, a shared checklist). Use when the user mentions MarkDown (the app), a .mdp file, "the document I have open", or asks for review comments or replies in it.
---

# Working in MarkDown

MarkDown is a Windows editor where the Markdown source *is* the document. The
`markdown` MCP server talks to the running app, so the user sees your changes as
you make them, formatted.

If a tool says MarkDown cannot be reached, ask the user to open it and turn on
**View > Allow Agents**. Do not edit the file on disk instead: the app would not
show the change, and saving from the app would overwrite it.

## Tools

`document` is the number from `list_documents`. Leave it out for the one in
front. `comment` is the number of a thread, `item` of a checklist item.

| Tool | Parameters (\* required) | What it does |
|---|---|---|
| `list_documents` | none | Open documents: number, name, path, unsaved, open comments |
| `open_document` | `path`\* | Open a .md, .txt or .mdp file, by full path |
| `read_document` | `document` | Source as it is now, and `selection` |
| `edit_document` | `document`, `edits` [{`old_text`, `new_text`}], `append` | Change the text |
| `list_comments` | `document` | Threads: number, quote, resolved, messages |
| `add_comment` | `quote`\*, `text`\*, `document` | Start a thread on some text |
| `reply_comment` | `comment`\*, `text`\*, `document` | Reply |
| `resolve_comment` | `comment`\*, `resolved`, `document` | Resolve; `false` reopens |
| `save_document` | `path`, `document` | Save |
| `new_document` | `text` | Open an unsaved draft, without moving the user to it |
| `close_document` | `document`\* | Close your own untouched draft |
| `read_checklist` | `document` | Items: number, text, done, who added it |
| `add_checklist_items` | `items`\* (list of text), `document` | Add to the checklist |
| `update_checklist_item` | `item`\*, `done`, `text`, `remove`, `document` | Tick, reword or remove |

There is no tool to see the rendered page.

## Start here

1. `list_documents`, or `open_document`.
2. `read_document` before changing anything. It includes unsaved work, and
   `selection` is what the user has highlighted: "this" or "the selected text"
   means that.
3. After changing, read again if the result matters. You cannot see the page,
   so check your tags are balanced.

## Writing and editing

- **Empty document:** there is nothing for `old_text` to match. Use `append`.
- **Adding at the end:** use `append`; it starts a new paragraph for you.
- **Changing text:** each `old_text` must appear exactly once. Add surrounding
  words until it does. Edits are applied in order, all or none.
- **Deleting:** give an empty `new_text`.
- Leave everything else as written. Do not reflow lines or restyle what you were
  not asked to.
- Keep `<cm id=N>` and `</cm>` around their text: they attach comments.
  Removing them removes the comment from view.
- Changes are left unsaved. The user can take yours back, without losing their
  own typing, with **Edit > Undo Agent's Change**.

## Work as you go

The user watches the document. For anything long, do not compose it all and
then write once: add it a section at a time with `append` or small edits, so
they can follow and redirect you early.

**Drafting aside.** When the text is not ready for their document (trying
alternatives, rewriting a section, assembling notes):

1. `new_document`, and keep the number it returns. Pass it on every call; with
   no `document`, tools act on the one the user is looking at.
2. Build the draft up there.
3. Move the result into their document with `edit_document`.
4. `close_document` the draft, so it does not pile up or ask to be saved. If it
   is refused, the user has touched it: leave it.

Do not draft aside for a small change. If the user asked for a new document,
use `new_document` and leave it open.

## Checklist

Each document has a checklist in the side panel, separate from its text, that
you and the user both edit.

- Read it when asked to "work through the list" or "check the plan", and before
  adding to it.
- For work with several steps, add the steps first, then tick each with
  `done: true` as you finish it. It shows the user where you are.
- Keep items short and concrete, one action each.
- Do not remove or reword the user's items unless asked. Tick one only when it
  is really done.
- A task list *in* the document (`- [ ]`) is different: it is part of the text.
  Use that when the user wants the list to be read as content.
- Like comments, the checklist is only saved in `.mdp`.

## Saving

Save only when the user asks.

- A document with a file: call `save_document` with no `path`.
- A new, untitled document: you must give `path`. Use where the user said, else
  the project you are working in, else their Documents folder. Say where you
  saved it. Missing folders are made.
- `path` also saves a copy under a new name, and the document then belongs to
  that file. It never replaces a different file that already exists.
- **Choose `.mdp` when** the document has comments, a checklist or local
  pictures, or the user wants one file to keep or send. Choose `.md` for repositories and other
  tools.
- Comments and checklists cannot be saved into `.md`; you will be told to use
  `.mdp`.
- If saving is refused because the file changed outside MarkDown, tell the user.
  Do not work round it.

## Markdown that works

Headings, bold, italic, ~~strikethrough~~, inline code, fenced code blocks,
quotes, bulleted, numbered and task lists (`- [ ]`), tables, links, images,
dividers (`---`), and front matter (shown as source).

Code is coloured when the fence names a language such as `rust`, `js`, `ts`,
`python`, `c`, `cpp`, `csharp`, `java`, `go`, `swift`, `php`, `ruby`, `lua`,
`bash` or `powershell`, and several other common ones.

**Not supported:** footnotes, maths, Mermaid or other diagrams, emoji
shortcodes. Do not use them expecting a rendered result.

## Formatting beyond Markdown

These are tags in the source. **Every one except `<br>` and `<img>` needs its
closing tag, in the same paragraph.** An unclosed tag shows as plain text.

| For | Write |
|---|---|
| Text colour | `<c red>text</c>` or `<c v=#2e86c1>text</c>` |
| Highlight | `<mark>text</mark>` or `<mark v=#ffd6d6>text</mark>` |
| Underline | `<u>text</u>` |
| Superscript, subscript | `x<sup>2</sup>`, `H<sub>2</sub>O` |
| **Letter** spacing (extra space between letters) | `<ls v=1.5>text</ls>` (-5 to 50) |
| **Line** spacing (space between lines) | `<lh v=2>text</lh>` (0.8 to 5) |
| Line break | `<br>` |

Colour names: `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `grey`; or
`#rgb` / `#rrggbb`.

`ls` and `lh` are easy to confuse. "Line spacing 1.5" is `<lh v=1.5>`.

Use formatting with restraint: it is for emphasis the user wants. In a `.md`
destined for other tools, prefer plain Markdown.

### Folding blocks

The opening tags and title go on one line, with blank lines around the content:

```
<details><summary>Title</summary>

Any Markdown here.

</details>
```

It starts folded. Write `<details open>` to start it open.

## Pictures

- Markdown: `![description](path-or-address)`.
- With size or wrapping:
  `<img src="…" alt="…" width=240 float=right>`. `float` is `left` or `right`;
  the text that follows flows around it. `height` also works.
- PNG, JPEG, GIF, WebP and BMP. **No SVG** (so no typical status badges).
- **Local files:** a full path, or one relative to the document. To pack a
  picture into a `.mdp`, refer to it by path and save: it is copied into the
  package and the link rewritten. Read the document again afterwards.
  - Only files that really are pictures are copied in.
  - A link leading outside a `.mdp` that was there when it was opened is not
    followed. If the user wants that picture, ask where it is and link to it
    again by a different path, such as the full one.
- **Online pictures** (web addresses and `//server/share` paths) load once the
  user allows them: by default a box in the picture's place shows the link and
  asks. Tell the user to expect that. They stay as links, even in `.mdp`, so they need a
  connection.
  - Use an address you have checked returns an image. Do not guess addresses.
    Some sites refuse odd sizes (Wikimedia allows only set thumbnail widths
    such as 250px).
  - Loading one tells that site the document was opened. Do not add trackers,
    and do not put anything from the document into an address.
  - If you chose the picture yourself, tell the user where it is from.

## The .mdp format

A `.mdp` is a zip holding `document.md` (the source you edit), `assets/` (its
pictures), `comments.json` (threads) and `checklist.json`. Never edit these by hand while it is
open; use the tools. The user can turn any document into plain Markdown with
**File > Export**: *Clean* drops the extended formatting and keeps the words,
*Compatible* keeps what ordinary HTML shows.

If `list_documents` or `open_document` gives `unrecognised_files`, the package
holds files MarkDown knows no use for. Tell the user; do not open or run them.

## Comments

- Asked to **review** rather than change, use `add_comment` and leave the text
  alone. One thread per point, on the shortest quote that identifies it.
- `quote` is source text, exactly once, including any `**` or tags inside it. It
  can be a heading or part of one. Code cannot be commented on.
- "This comment" or "the one saying resolve this" may be on any text: call
  `list_comments` and read the messages.
- Answer with `reply_comment`. Resolve only when the user asks, or when you were
  asked to act on the comments and have done what that one wanted.
- Your comments are signed with your name.
