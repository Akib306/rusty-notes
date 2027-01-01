# Writing guide

Switch to **Source** to see how these examples are written.

## Format a line
Start a heading with `#` and Space. Try **bold**, _italics_, ~~strikethrough~~
or `inline code` and watch the formatting appear when you finish typing the
closing delimiter. Press Return to render a draft line or pasted Markdown.

> Your notes stay editable in any Markdown editor.

Select a phrase and press **⌘U** to <u>underline it</u>. The color menu
changes the <span color="green">text</span> or <span color="yellow_bg">highlight</span>.

## Organize a note

[] Click the box to finish this task
[x] A completed task

> [!toggle] Packing list
  - Notebook
  - Pencil

Type `>` and Space to start a toggle. Indent children below it with Tab or
two spaces. Click the arrow to fold the list.

<aside>
💡 Press **⌘E** to see the Markdown behind this callout.
</aside>

## Compare values

Click **Insert table** and choose a size on the grid. Type the first heading,
then press Tab to move to the next cell. Shift+Tab goes back. Press Tab in
the last cell to add a row.

| Square side | Area |
| :--- | ---: |
| 2 | 4 |
| 3 | 9 |

Use $A = s^2$ for the area. Click in the formula to edit it.

## Follow a link
Use `[[Welcome]]` to link by name. Give it a label with [[Welcome|Back to Welcome]], or follow [a relative path](Welcome.md). Paste a web address and press Return to make it clickable. Web links open in your default browser.

## Add code
Type three backticks on a blank line in **Live**. The closing fence appears automatically. Pick a language in the block header and start typing. Press Down Arrow on the last line to leave the block.

```rust
fn main() {
    println!("Hello from Rusty Notes!");
}
```

## Add a picture
Paste an image, drag it into the note, or choose **Insert image**. Rusty Notes keeps a copy beside the note in the Attachments folder. You can also reference a file in the vault with `![Sunset](Photos/sunset.jpg)`.

## Shortcuts
- **⌘N** for a new note and **⌘O** to open a folder
- **⇧⌘O** to open another Markdown file alongside the current folder
- **⌘P** to find a note and **⌘W** to close it
- **⌘B** for bold, **⌘I** for italics and **⌘K** for a link
- **⌘E** to toggle source and **⌘S** to save now
- **⌘R** to refresh the file list and image previews

[[Welcome|Back to the first note]]
