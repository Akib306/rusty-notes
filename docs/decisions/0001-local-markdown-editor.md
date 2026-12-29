# ADR 0001 — A local Markdown editor in Rust

Accepted on 2026-12-29

## Context

A writer should be able to open an existing folder, follow a link to a related
note and edit both files offline. Formatting should appear as soon as the writer
completes a Markdown construct. A folder with thousands of notes should cost
little memory until the writer opens those notes. The desktop targets are macOS,
Windows and Linux.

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
- Keep one editable buffer per open path. Selecting an open note focuses its
  existing tab. Closing it releases the buffer and its undo history.
- Debounce writes. Check the previous on-disk content before saving, stage the
  updated bytes in the same directory and replace the file atomically. Keep
  unsaved text open on failure. The content check detects ordinary external
  edits but cannot lock out another writer racing the final replacement.

### Editing and rendering

Use [pulldown-cmark's offset iterator](https://docs.rs/pulldown-cmark/0.13.6/pulldown_cmark/struct.Parser.html#method.into_offset_iter)
to derive formatting and link ranges from the active Markdown buffer. Keep
the original string authoritative for editing, saving, undo and copying. In
live mode, hide completed delimiters with one zero-width glyph per source
character, retain newlines and expose syntax for editing. Source mode shows
every character. Test character positions with non-ASCII text.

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
viewport-based text layout later.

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
