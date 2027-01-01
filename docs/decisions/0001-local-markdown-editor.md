# ADR 0001 — A local Markdown editor in Rust

Accepted on 2026-12-29

## Context

A writer should be able to open an existing folder, follow a link to a related
note and edit both files offline. Keep the line under construction readable as
Markdown until the writer completes an input shortcut or presses Return. A folder with thousands of notes should cost
little memory until the writer opens those notes. The MVP targets macOS. Other desktop platforms are deferred.

## Decision

Use a single Rust application with [eframe and egui](https://docs.rs/eframe/0.38.1/eframe/)
and the wgpu renderer. Use native folder dialogs. Ship fonts and icons with the
app and allow system font fallback for missing glyphs. The editor needs no
network, account, background service or JavaScript runtime.

### Storage and navigation

- A vault is an ordinary directory. Keep a sorted index of relative Markdown
  paths and load UTF-8 text on demand. Skip hidden entries and symbolic links.
  Keep application preferences outside the vault.
- Resolve relative Markdown links from the source file. For wiki links, try a
  sibling first, then a vault-relative path, then a unique filename. Ambiguous
  or out-of-vault targets must never silently open a different file.
- Dispatch web links separately from vault resolution. Only HTTP and HTTPS
  addresses go to the system browser. Use the macOS file viewer API to reveal
  a checked vault or note location in Finder.
- The sidebar is the file switcher. Keep the vault tree collapsible and
  virtualize visible rows. Show individually opened external files above it.
  Resolve saves, links and images for those files from their parent folders
  without indexing unrelated directories. Keep one editable buffer per file.
  Closing a note releases the buffer and its undo history.
- Debounce writes. Coordinate saves and renames across Rusty Notes instances
  with a nonblocking file lock. Stage bytes in the same directory and preserve
  permissions and supported user metadata. Check the previous content hash and
  verify that the path still points at the locked file immediately before
  atomic replacement. Keep unsaved text open on failure. An external writer
  that ignores advisory locks can still race the final replacement.

### Editing and rendering

Use [pulldown-cmark's offset iterator](https://docs.rs/pulldown-cmark/0.13.6/pulldown_cmark/struct.Parser.html#method.into_offset_iter)
to derive formatting and link ranges from the active Markdown buffer. Keep
the original string authoritative for editing, saving, undo and copying. In
live mode, hide completed delimiters with one zero-width glyph per source
character, retain newlines and expose syntax for editing. Source mode shows
every character. Test character positions with non-ASCII text.

Keep the draft line per note independently of autosave. Mask that line with
the same number of bytes during parsing so an unfinished fence or link cannot
change surrounding content. Preserve each source character's cursor slot in
the rendered layout. Use the effective light or dark palette for syntax and
selection. Highlight fenced code with bundled syntect definitions and copy
only the body. In Live, a standalone typed opening fence inserts its closing
fence and puts the caret in the body. Local PNG and JPEG previews decode on a background thread with
file, pixel and count limits. Attachments use relative links and never
overwrite an existing file.

Interpret only paired inline color spans from a small fixed palette. Treat all
other HTML as literal text. Never evaluate scripts, general CSS, remote images
or embedded pages. This preserves portable Markdown and bounds the renderer's
responsibilities.

## Alternatives and consequences

A webview with a rich document editor offers mature editing tools but adds a
browser engine, an application bridge and a second representation to reconcile
with Markdown. Separate platform-native controls would require three editor
implementations. The Rust text widget gives us one code path and direct control
of the layout, at the cost of implementing Markdown interactions and testing
caret behavior ourselves.

The file scan visits each entry once and sorts the resulting paths. Render only
visible rows in the sidebar. Parse the active note when its content changes,
then reuse its source ranges while the cursor moves. The text widget keeps
full snapshots for undo, so bound the history based on the size of the note
when it opens. Very large single notes may require incremental parsing and
viewport-based text layout later. Live indexes the start of each wrapped row
when it lays out decorated documents. It uses that index to skip offscreen
code blocks, callouts, dividers and table lines during painting.

### Renderer experiment

On an Apple silicon Mac, compare release builds with the same 1120 × 770 point
window at 2× scale and Welcome open. The small vault holds the two starter
notes. The large vault adds 9,998 notes of about 8 KiB each in 100 folders.
For each configuration, take four RSS samples 200 ms apart starting 1.2 seconds
after launch. Repeat twice, reversing the order of the vaults. The numbers
below give the range of the two run medians, rounded to whole MiB.

| Renderer | 2 files | 10,000 files |
| --- | ---: | ---: |
| Glow with OpenGL | 122 MiB | 124–125 MiB |
| wgpu with Metal | 111–112 MiB | 114 MiB |

The wgpu trial saved about 10 MiB at idle. The release binary grew from about
9 MiB to 13 MiB. Choose wgpu for its lower measured memory use and support for
Metal, Direct3D and Vulkan. Limiting the font atlas to 2,048 pixels produced
mixed results, so keep its default. These measurements include window buffers
and platform services. They describe one Mac with one open note and do not
predict other GPUs, window sizes, operating systems or large active documents.

The final ad hoc signed macOS bundle, built with only wgpu enabled, measured
about 101 MiB with two notes and 102–104 MiB with 10,000 notes using the same
procedure. Treat these as local smoke-test results. The package and enabled
features changed together, so the difference from the renderer trial cannot
be attributed to one change.
