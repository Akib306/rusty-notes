# ADR 0002 — Markdown from Notion in a local editor

Accepted on 2026-12-30. This extends the rendering decision in [ADR 0001](0001-local-markdown-editor.md).

## What the desktop app distinguishes

A static review of Notion 7.48.0 and its locally cached editor JavaScript
found different conventions for typing, opening a Markdown file and exporting
blocks. The shortcut list assigns `> ` to a toggle and `" ` to a quote. The
file exporter writes `> ` for a quote and uses the same bullet marker for
toggles and ordinary list items. It also writes pipe tables, double-dollar
equations, `<u>` for underline and `<aside>` around callouts.

Live applies Notion's editing shortcuts in the existing editor. Space
commits heading, list, task, toggle and quote markers. Closing a paired
delimiter commits inline formatting. Return commits pasted Markdown and
draft lines. The caret can reopen inline syntax and folded toggle children.

The toggle shortcut writes `> [!toggle]` so the toggle survives reopening
and a standard `>` quote can keep its meaning. Live also reads the older
toggle syntax with indented children below a top-level `> Title`.

## Rendering decisions

- Keep the note string authoritative. Markdown offsets are UTF-8 bytes.
  The egui job keeps one Unicode scalar per source scalar, including hidden
  syntax. Folding reduces row height without removing source positions.
- Use pulldown-cmark events for lists, tables, links, code and math.
  Measure formatted table cells with the current font metrics. Skip grid
  placement for wide or irregular input so content stays accessible.
- Handle a small set of paired inline tags and standalone callout delimiters.
  Accept palette names and the existing color style. Leave unrecognized
  markup visible. Never evaluate arbitrary HTML, JavaScript or CSS.
- Share preview caching and background scheduling across local images and
  equations. The equation renderer uses the bundled STIX fonts. Cap source
  length, parser depth, preview count and raster size before allocating an
  image. Invalid input falls back to editable text. LaTeX support depends on
  the native renderer and may differ from KaTeX.
- Live unescapes table pipes, flattens single-column tables, hides
  reference definitions and centers standalone double-dollar equations.
  Local note links, expandable toggles and image previews use their
  Markdown source. HTTP and HTTPS links open in the browser.

## Editor performance

Timing used a release build on the same Mac, with seven batches of 20
headless egui frames after warm-up. The edit workload changed one character
between layouts. Times below are median milliseconds per frame and exclude
disk writes. The unified renderer was measured twice.

| Note and workload | Previous Live | Previous Notion view | Unified Live |
| --- | ---: | ---: | ---: |
| 87.6 kB standard note, unchanged | 0.55 | 0.42 | 0.51–0.61 |
| 87.6 kB standard note, edited | 3.96 | 4.25 | 3.98–4.06 |
| 39.2 kB mixed note, unchanged | 0.35 | 0.35 | 0.36 |
| 39.2 kB mixed note, edited | 2.49 | 3.39 | 2.58–2.62 |

Ordinary equations now use the native parser's offsets. The compatibility
pass handles delimiter patterns such as padded, adjacent or multiline math.

## Offline comparison on 2026-12-30

The earlier separate Notion view matched 877 of 905 inputs at both widths
and 123 of 125 targeted cases. These counts describe that historical build. Both themes gave the same results on the selected fields.
All 3,620 layouts preserved the source character count and newlines.

| Layout width | Original Live matched | Notion view matched | Notion view differed |
| --- | ---: | ---: | ---: |
| 640 points | 553 | 877 | 28 |
| 160 points | 551 | 877 | 28 |

The two remaining targeted differences cover URLs inside fenced code and
unsupported TeX. Rusty Notes displays the original URL in the code block.
Notion's converter adds angle brackets to it. Rusty Notes displays editable
formula text when the local typesetter cannot produce a preview. Other
differences include table interruption after paragraph text, duplicate
reference definitions and some links embedded in formatted text. The link comparison counts
repeated targets in separate formatted runs of a label. Rusty Notes stores
a single destination for that label.

### Original Live comparison

The original audit compared the previous Live implementation with Notion's
file-preview path. The preview, typing and export paths use different rules.

| Markdown input | Notion preview block conversion | Rusty Notes Live |
| --- | --- | --- |
| `Before $$x^2$$ after` | Inline equation | Display math style |
| `$$x^2$$` on its own line | Equation block | Display math style |
| `~gone~` | Literal tildes | Strikethrough |
| `~~gone~~` | Strikethrough | Strikethrough |
| `[] Task` | Text | Clickable checkbox |
| `- [x] Task` | Checked task | Checked task |
| `- [X] Task` | Bullet with literal `[X]` | Checked task |
| `> Title` followed by two spaces and `child` on the next line | Quote | Toggle |
| `one &amp; two` | Displays an ampersand | Keeps the entity spelling |
| `www.example.org` | HTTP target | HTTPS target |
| `Plan.md` | HTTP target | Plain filename |

That version of Live displayed escaped pipes and reference definitions as
source and rendered exported `<aside>` tags as callouts.

The comparison used 905 distinct inputs. The pulldown-cmark 0.13.6 test
suite supplied 652 CommonMark examples, 14 GFM examples and 114 additional
examples covering math, tables, strikethrough and wiki links. Another 125
inputs exercised the preview, shortcuts, exports and mixed syntax. The
original targeted set had 45 differences at 640 points. Two additional
equations fell back to source at 160 points.

### Method and scope

The offline probe followed the preview's cached JavaScript through
Markdown conversion, the Notion math plugin, DOMPurify with external
content disabled and HTML-to-block conversion. A temporary DOM, synthetic
IDs and local adapters for application utilities, token normalization and
record creation captured the requested blocks before persistence.

The Rust probe used a temporary instrumented copy of the working tree.
It ran the editor parser, equation rasterizer and egui layout with no draft
or caret. The updated comparison reused the captured Notion block output
and ran the Rust probe with the Notion view selected. Neither side loaded
image files. The probes used zero sign-ins or MFA prompts.

The comparison checked text without whitespace or structural list, quote
and table markers, explicit formatting on matching text, basic block
kinds, normalized link targets, and equation source and mode. Heading
levels four through six share a visual level. Matching fields leave
nesting depth, spacing, pixel appearance and interactive behavior unverified.
No signed-in workspace was opened. The separate Notion-flavored Markdown
dialect and workspace objects such as mentions and databases were outside
the runtime test.

## REA evidence and limits

The installed desktop shell was Notion 7.48.0. Cached editor assets can
update independently of the shell. Direct inspection of the file-open
handler showed it passing a filename and contents to a preview session.
The cached preview uses the clipboard converter with images disabled.
The offline experiment exercised that conversion path separately from REA's
static analysis.

The REA JavaScript deadline was raised from five to twenty minutes per
source for the verification run. The two largest scripts still timed out
during semantic analysis. The CLI retained partial observations. Four
unpacked native components differed from the archive's recorded hashes.
The two selected shell scripts matched their recorded hashes. The probe
did not load those native components.

- Clipboard and Markdown conversion modules, including the exporter,
  `ev_059a4e1b41775b3fd0b900f4f75f0155e67c6ca33c1d8be33007ad66576d8a10`.
- Shortcut, preview and Notion-flavored Markdown sources, all three parsed,
  with a timeout on the last source,
  `ev_43e72f6731c03233a1a2eb3ffc58ec5a8fb9600ac4bc4c79170fd7c66113b895`.
- Shell manifest, tab renderer and main script, with a timeout on the main
  script, `ev_912e7825e91de4e593d29404f7c934ce2eb9f51b9426213c1ae5557693a72a47`.
- Focused extracts of the shell preview handlers and four Notion-flavored
  Markdown modules, respectively,
  `ev_37f44fb3079841799fab3e41437eed49c81749a4afbcb94cb46c24d65524753d`
  and `ev_b3c4d56bc3f085c315002e2b437644ea6b49571f0387eade58fc6606dea52e6f`.
  All eight extracts parsed. They establish syntax within the selected
  code only.
- Markdown converter and math plugin,
  `ev_6c5d4b13dcfcd453c2dbfd611f4763f099e744047db4dc8e5ce68ea93f327324`.
- Clipboard and HTML-to-block conversion,
  `ev_f81b7f3c9c39b1152c5e5f81eb9dd1cf86652895a9db12833da07a3c5b549880`.
  Both pairs of sources parsed without syntax failures. Some semantic
  relationships remain unknown.

- Follow-up REA analysis of the focused math module,
  `ev_a14359d03ed77d3182198bce89894815c2d3f8e931ae88816c580867ddd0324c`.
  The analysis used the cached JavaScript without opening the application.
