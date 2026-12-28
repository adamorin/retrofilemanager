# File Manager (winfile-rs)

A replacement for Windows Explorer written in Rust, styled after the Windows 3.11
File Manager. Each pane is a directory window with the folder tree on the left and
the folder contents on the right. The main window can be **split** so you see two
folders at once, which makes drag and drop and comparing folders easy.

## Build and run

```powershell
cargo run --release
```

The program is `target\release\winfile.exe`, a single exe with no extra files.

## Layout

- **Menu bar**: File, Tree, View, Options, Window and Help, as in WinFile.
- **Toolbar**: buttons for single/split view, swap, compare, copy/move to the other
  pane, delete, new folder and refresh.
- **Panes**: each pane has its own caption (highlighted when active), drive bar, path bar,
  pinned folders, folder tree and contents list. Drag the gap between the tree and the list to resize
  them. Drag the gap between the two panes to resize those too.
- **Status bar**: what is selected, totals, free disk space (when the tree has focus),
  and the colour legend while comparing.

## Split view

| Action | How |
|---|---|
| Side by side | toolbar **Split \|** or *Window > Split Side by Side* |
| Top and bottom | toolbar **Split —** or *Window > Split Top and Bottom* |
| Back to one pane | **Single**, or the **×** in a pane's caption |
| Swap panes | **Swap** |
| Show this folder in the other pane | *Window > Same Folder in Other Pane*, or right-click a folder > *Open in Other Pane* |

## Pinned folders

The **Pinned** section above the tree holds shortcuts to folders. Both panes share it, and it stays
in place while the tree scrolls.

| Action | How |
|---|---|
| Pin a folder | Drag it onto the **Pinned** heading, right-click it > *Pin to Top of Tree*, or press Ctrl+D for the current folder |
| Go to a pinned folder | Click it |
| Unpin | Click its tack, or right-click > *Unpin* |
| Change the order | Right-click > *Move Up* or *Move Down* |
| Fold or unfold the section | Click the **Pinned** heading |

Dropping files on a pinned folder copies or moves them into it. Pins follow folders that you
rename in this program. If a pinned folder is missing, for example because its drive is not
connected, the pin stays and clicking it explains why.

## Skins

Choose *Options > Classic Skin* for the Windows 3.11 look or *Options > Modern Skin* for a flat,
light look with larger rows. The change is immediate and is remembered.

## Drag and drop

Drag files or folders from a list onto:
- the other pane's list (drops into the folder it is showing),
- a folder or `..` in either list,
- a folder in either tree, or a pinned folder,
- a drive letter in the drive bar.

As in WinFile and Explorer, a drag **moves** within the same drive and **copies**
between drives. Hold **Ctrl** to force a copy, or **Shift** to force a move. A label
next to the pointer shows which one will happen. You can also drop files from Explorer
onto a pane.

By default every mouse drop asks for confirmation (*Options > Confirm Mouse Operations*).
If any names already exist at the destination, you can choose **Replace All**,
**Skip Existing** or **Cancel**. Copies and moves run in the background with a
progress window and a Cancel button.

## Comparing folders

With the window split, click **Compare** (or *Window > Compare Panes*). Each entry
gets a colour and a bar at its left edge:

- **blue**: only in this pane
- **green**: newer in this pane
- **red** (maroon in the Classic skin): older in this pane
- **purple**: same date but different size, or a file in one pane and a folder in the other
- **black**: identical (same size, timestamps within 2 seconds)

**Select Diffs** selects every entry that differs in both panes, ready to drag across
or copy with **Copy →**.

## Keyboard

| Key | Action |
|---|---|
| Arrows, PgUp/PgDn, Home/End | Move the cursor (add Shift to extend the selection) |
| Enter | Open a folder, or open a file with its program |
| Backspace / Alt+Up | Parent folder |
| Alt+Left / Alt+Right | Back / Forward |
| Tab | Cycle between tree, list and the other pane |
| Letters | Jump to the first name starting with what you type |
| Space | Toggle selection of the current item |
| F5 | Refresh |
| F7 / F8 | Move / Copy (asks for a destination; defaults to the other pane) |
| F2 | Rename |
| Del / Shift+Del | Delete to Recycle Bin / delete permanently |
| Ctrl+Shift+N | Create directory |
| Ctrl+A | Select all |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste between panes and folders |
| Ctrl+D | Pin or unpin the current folder |
| Ctrl+L | Go to a folder |

In the tree: Left/Right collapse and expand, and Enter toggles a branch.

## Other details

- Folders refresh by themselves when their contents change on disk.
- Right-click items, folders in the tree, or the empty list area for a context menu
  (including the Windows *Properties* sheet).
- *View > Show Hidden/System Files* shows hidden and system files.
- The folders, split mode, options, skin and pins are saved in `%APPDATA%\winfile-rs\settings.ini`.

## Limitations

- You can drop files from Explorer onto the app, but dragging files *out* of the app
  into other programs is not supported yet. That would need an OLE drag source.
- The clipboard (Ctrl+C/X/V) is internal to the app and is not shared with Explorer.
- Icons are drawn by the program; per-file-type shell icons are not used.
- A folder on a slow or disconnected network drive can freeze the window while it is read.

## Design documentation

See [docs/](docs/README.md) for the architecture, design decisions and known risks.
Run the unit tests with `cargo test`.
