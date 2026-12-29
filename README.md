# Rusty Notes

A local Markdown notebook for macOS, Windows and Linux. Open a folder, edit
its files directly and follow links between notes in tabs. The app runs
offline. It needs no account, server, database or sync service.

## Start writing

Use **Open vault** to choose a folder. An empty folder works too. Rusty Notes
looks for UTF-8 `.md` and `.markdown` files in the folder and its subfolders.
Dot-prefixed entries and symbolic links are skipped. The sidebar searches
filenames and folder names. Press Enter to open the first match.

With no folder selected, the first launch creates two editable starter notes
in the app's **My notes** folder. Click **Writing guide** in the Welcome note
to try a link. Hover over the vault name in the sidebar to see the full path.
Choosing a vault remembers its path for the next launch. Rusty Notes keeps
this preference and its starter files outside your own vaults.

Use **New note** and enter a title. A name like `Projects/Launch` creates
`Projects/Launch.md` and any missing folders. Existing files are protected.

## Live Markdown

Type `# ` for a heading, `**bold**`, `_italic_`, `~~strikethrough~~` or
inline code with backticks. Lists, task markers, quotes and code blocks also
have live styling. Put the caret inside formatted text to reveal its inline
syntax. **Source** shows the complete Markdown. Copying preserves the source.

Select text and use the toolbar to apply a color. The five choices are blue,
green, orange, red and purple. For example, a green selection is stored as
`<span style="color: green">text</span>`. Other HTML stays visible as text.
The app never runs scripts or fetches remote content.

Click a local link to open the target in a tab. A note already open gets focus.

| Markdown | Result |
| --- | --- |
| `[[Plan]]` | Look for a sibling, a vault-relative note, then a unique filename |
| `[[Projects/Plan\|Roadmap]]` | Show “Roadmap” and open the specified note |
| `[Plan](../Projects/Plan.md)` | Resolve a path from the current note's folder |
| `[Ideas](Next%20steps.md)` | Open a file with a space in its name |

Include a folder when filenames are ambiguous. Links cannot leave the vault.
Fragments such as `#section` open the file without scrolling to that heading.

## Shortcuts

Use Command on macOS or Control on Windows and Linux.

| Key | Action |
| --- | --- |
| O | Open a vault |
| N | Create a note |
| P | Find a note by path |
| R | Refresh the file list |
| B / I / K | Apply bold, italic or a wiki link |
| E | Switch between live and source view |
| S | Save pending edits |
| W | Close the active tab |

The editor saves after 650 ms without typing and flushes pending changes when
you close a tab, switch vaults or quit. If the file changed on disk, the editor
keeps your draft open. **Save a copy** writes it under a new name. **Reload
from disk** asks before discarding edits. Refresh rescans names only. To see
an external edit in a clean tab, close it and reopen the note.

## Build and run

Install [stable Rust](https://rustup.rs/) with your platform's native build
tools. The first build downloads the dependencies in `Cargo.lock`. For Linux
use a desktop with an XDG file portal. The Ubuntu package list is in
[the desktop workflow](.github/workflows/ci.yml).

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
tradeoffs and initial memory measurements. The app indexes paths in memory
and lays out the active note as a whole. Large individual documents can still
be expensive. File scanning and saves currently run on the UI thread.

Inter is bundled under the [SIL Open Font License](assets/fonts/OFL.txt).
Toolbar icons come from [Phosphor](https://phosphoricons.com/) via
`egui-phosphor`.
