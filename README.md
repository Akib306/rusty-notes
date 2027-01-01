# Rusty Notes

A local Markdown notebook for macOS. Open a folder, edit
its files directly and switch notes from the sidebar. Editing works
offline. It needs no account, server, database or sync service.

## Start writing

Use **Open folder** to choose a folder, also called a vault. An empty folder
works too. Rusty Notes looks for UTF-8 `.md` and `.markdown` files in the
folder and its subfolders.
Dot-prefixed entries and symbolic links are skipped. Click a folder in the
sidebar to expand or collapse it. Search checks filenames and folder names,
including collapsed folders. Press Return to open the first match.

To open a Markdown file alongside your current folder, click **Open file**
next to **New note**, press **⇧⌘O**, or drop the file into the window.
Outside files appear under their own collapsible folders above the main tree.
Only files you open appear there. Their relative links and attachments use
their own parent folder. Hover over a note and click the close button to
release it. Closing the last outside file removes its folder from the sidebar.
Notes in the main folder stay listed when closed.

Right-click or Control-click a file in the sidebar and choose **Rename**,
or press **F2** to rename the current note.
Type a new name and press Return or click the checkmark. Escape cancels.
The file stays in its folder and keeps its extension unless you specify
`.md` or `.markdown`. Renaming leaves note contents and links unchanged.

With no folder selected, the first launch creates two editable starter notes
in the app's **My notes** folder. Click **Writing guide** in the Welcome note
to try a link. Hover over a top-level folder to see its full path.
Right-click or Control-click it or a note to **Show in Finder** or
**Copy Path**. The main folder is remembered for the next launch.

Click the moon or sun at the bottom right of the sidebar to switch between
light and dark. The app follows macOS until you make your first choice,
then remembers it outside the vault.

Use **New note** and enter a file name. A name like `Projects/Launch` creates
an empty `Projects/Launch.md` and any missing folders. Existing files are protected.

## Live Markdown

Existing notes open rendered in **Live**. Press **⌘E** to switch to
**Source**. Put the caret inside formatted text to reveal its syntax.
Copying preserves the original Markdown.

- Press Space after a heading, list, task, toggle or quote marker to render
  the block as you type.
- Finish `**bold**`, `*italic*`, `~strike~` or inline code to render it on the
  closing delimiter. Completed links and equations also render as you type.
- Press Return to render pasted Markdown or finish a draft line. Type
  `---` on its own line to insert a divider.

Select text and open **Text color and highlight** to change the foreground or
background. Each column has a default option and nine colors. Choose **default**
in one column to clear that style while keeping the other. Text color uses
`<span style="color: green">text</span>`. Rusty Notes also reads Notion spans
like `<span color="green">text</span>` and `<span color="yellow_bg">text</span>`.
Only recognized formatting tags and colors are styled. The app never runs
scripts or fetches remote content.

### Lists, quotes and callouts

- Use `- `, `* `, `+ ` or `• ` for bullets and `1. ` for a numbered list.
- Start a task with `[] `, `[ ] ` or `- [ ] `. Click its box to check or
  uncheck it. Completed tasks use `[x]` and appear crossed out.
- Type a double quote and Space for a quotation. Markdown quotes that start
  with `> ` also render as quotes.
- Type `>` and Space to make a toggle. Rusty Notes saves it with
  `> [!toggle]` on the title line. Indent each child below the title with
  Tab or two spaces. Click the arrow to fold or unfold the group. Unchanged
  groups stay folded while you edit other lines or switch between open notes.
- Wrap a callout in `<aside>` and `</aside>` on separate lines. The same
  works with `<callout>` and `</callout>`. The body can contain Markdown.

### Tables and equations

Click **Insert table** next to the image button, then click a grid square to
choose the number of columns and rows. The first row holds the headings.
Start typing to replace the first heading. In **Live**, press Tab to select
the next cell or Shift+Tab to go back. Tab in the last cell adds a row.

In **Source**, the table uses pipes and a separator row. Colons indicate left,
center or right alignment. If the columns are too wide for the window, the
editor keeps the separators and wraps the rows.

```md
| Item | Quantity |
| :--- | ---: |
| Notebooks | 3 |
| Pens | 12 |
```

Use `$x^2$` for inline math and `$$` around a display equation. Click inside
an equation to edit the LaTeX. Typesetting runs locally. The first 64
equations can preview, with a 4 KiB limit per expression and bounded image
dimensions. Unsupported or oversized expressions keep their Markdown.

### Code and pictures

Type three backticks on an empty line in **Live**. Rusty Notes adds the
closing fence and places the caret inside the block. Choose a language in
the header. Press Down Arrow from the last code line to move past the fence.
Pasted text and **Source** keep literal backticks. To wrap a selection, click
**Code block**. Lines wrap to the editor width. **Copy** copies just the code.
Unknown languages render as plain code.
If the file ends at the closing fence, moving past it leaves the file
unchanged until you type on the new line.

Use **Insert image**, drop a PNG or JPEG into an open note, or paste an image
with ⌘V. Rusty Notes stores a copy in an `Attachments` folder next to the note.
Identical imports share a file. Removing a reference leaves the file in place.
Existing images inside the vault also work with `![Photo](photos/trip.jpg)`
or `![[photos/trip.jpg]]`. The app never downloads remote images.

Previews are limited to the first 16 image references per note, 32 MiB and
32 megapixels per image. Missing or unsupported images keep their Markdown.
Refresh with ⌘R after changing an image outside the app.

### Links

Paste an HTTP or HTTPS address, use `<https://example.org>` or write
`[Example](https://example.org)`. Click the rendered link to open your
default browser. Recognized bare domains such as `www.example.org` use
HTTPS. File URLs and other application schemes stay inactive.

Click a local link to select its target in the sidebar.

| Markdown | Result |
| --- | --- |
| `[[Plan]]` | Look for a sibling, a vault-relative note, then a unique filename |
| `[[Projects/Plan\|Roadmap]]` | Show “Roadmap” and open the specified note |
| `[Plan](../Projects/Plan.md)` | Resolve a path from the current note's folder |
| `[Ideas](Next%20steps.md)` | Open a file with a space in its name |

Include a folder when filenames are ambiguous. Note links stay inside the vault.
Fragments such as `#section` open the file without scrolling to that heading.
Names with dots such as `[[Project.dev]]` stay local. Include `https://` or
`http://` to open a website from a wiki link.

## Shortcuts

Hold Command with each key.

| Key | Action |
| --- | --- |
| O | Open a folder |
| Shift + O | Open a Markdown file alongside the vault |
| N | Create a note |
| P | Find a note by path |
| R | Refresh the file list and images |
| B / I / U / K | Apply bold, italic, underline or a wiki link |
| E | Switch between live and source view |
| S | Save pending edits |
| W | Close the active note |

Formatting shortcuts apply while the editor has focus. You can also select
text and click the toolbar to format the selection.

The toolbar shows the word count and save status. Click the save icon to
save immediately. The editor saves after 650 ms without typing and flushes
pending changes when you close a note, switch vaults or quit. Saving keeps
Finder tags on macOS. If a file changes on disk or another Rusty Notes window
is saving it, your draft stays open. Use **Retry** after the other save finishes.

**Save a copy** writes the draft under a new name. When you choose a different
folder, the copy uses relative paths to existing images in the vault. For
outside notes, Rusty Notes imports referenced local PNG and JPEG images into
the copy's `Attachments` folder, reusing identical files. **Reload from disk**
asks before discarding that note's edits. Refresh rescans names and image
previews. To see an external edit in a saved note, close and reopen it.

## Build and run

The MVP targets macOS. Install [stable Rust](https://rustup.rs/) and the
Xcode Command Line Tools. The first build downloads the dependencies in
`Cargo.lock`. The existing CI checks on other platforms are for portability.

Choose one launch command from the project directory.

```sh
cargo run --release --locked
cargo run --release --locked -- "/path/to/vault"
cargo run --release --locked -- "/path/to/vault/Plan.md"
```

A file argument uses its parent as the vault. A command-line path applies to
that run only. Once built, launch the executable directly from `target/release`.
On macOS, `./scripts/bundle-macos.sh` builds and signs a local
`target/release/Rusty Notes.app` that you can open in Finder. The signature is
ad hoc for local use. It requires no Apple account.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The tests use temporary vaults and simulated editor input. See
[ADR 0001](docs/decisions/0001-local-markdown-editor.md) for the design,
tradeoffs and initial memory measurements. [ADR 0002](docs/decisions/0002-notion-markdown.md)
covers Markdown compatibility and rendering limits. The app indexes paths in memory
and lays out the active note as a whole. Large individual documents can still
be expensive. File scanning and saves currently run on the UI thread.

To measure sidebar performance, run
`cargo test --locked --release sidebar_timings -- --ignored --nocapture`.
The test uses 10,000 indexed paths in 100 folders and a 1120 × 770 window.
It warms up each operation, then reports nine batches of 100 iterations
in nanoseconds per operation. Drawing includes egui layout and tessellation.
Switching alternates between two open notes at opposite ends of the list.
The timings exclude disk access, editor layout and GPU rendering.

Run `cargo test --locked --release editor_timings -- --ignored --nocapture`
to measure warm editor frames in Live and Source on an 87,600-byte note.
The test reports seven batches of 30 frames without disk access or GPU drawing.

Run `cargo test --locked --release decoration_timings -- --ignored --nocapture`
to measure Live rendering on large notes with code blocks, callouts, dividers,
tables and plain text. Each case reports the median of five unchanged frames
and five single-character edits in a 700 × 490 point window.

Inter is bundled under the [SIL Open Font License](assets/fonts/OFL.txt).
Toolbar icons come from [Phosphor](https://phosphoricons.com/) via
`egui-phosphor`.

Equation previews use [latex-rust](https://crates.io/crates/latex-rust)
and STIX Two fonts. See the [renderer and font notices](assets/licenses/latex-rust.txt).
