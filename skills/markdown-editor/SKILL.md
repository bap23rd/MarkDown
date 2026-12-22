---
name: markdown-editor
description: Read, write, format and comment on documents in the MarkDown editor through its `markdown` MCP server, and make full use of its .mdp format (colour, highlight, spacing, wrapped and resized images, folding blocks, comment threads). Use when the user mentions MarkDown (the app), a .mdp file, "the document I have open", or asks for review comments or replies in it.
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
front. `comment` is the number of a thread.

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

There is no tool to create a tab, close one, or see the rendered page.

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

## Saving

Save only when the user asks.

- A document with a file: call `save_document` with no `path`.
- A new, untitled document: you must give `path`. Use where the user said, else
  the project you are working in, else their Documents folder. Say where you
  saved it. Missing folders are made.
- `path` also saves a copy under a new name, and the document then belongs to
  that file. It never replaces a different file that already exists.
- **Choose `.mdp` when** the document has comments or local pictures, or the
  user wants one file to keep or send. Choose `.md` for repositories and other
  tools.
- Comments cannot be saved into `.md`; you will be told to use `.mdp`.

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
- **Online pictures** load when the user has **View > Internet Access** on (the
  default). They stay as links, even in `.mdp`, so they need a connection.
  - Use an address you have checked returns an image. Do not guess addresses.
    Some sites refuse odd sizes (Wikimedia allows only set thumbnail widths
    such as 250px).
  - Loading one tells that site the document was opened. Do not add trackers,
    and do not put anything from the document into an address.
  - If you chose the picture yourself, tell the user where it is from.

## The .mdp format

A `.mdp` is a zip holding `document.md` (the source you edit), `assets/` (its
pictures) and `comments.json` (threads). Never edit these by hand while it is
open; use the tools. The user can turn any document into plain Markdown with
**File > Export**: *Clean* drops the extended formatting and keeps the words,
*Compatible* keeps what ordinary HTML shows.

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
