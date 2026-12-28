# File Manager: architecture and design

| | |
|---|---|
| **System** | File Manager (`winfile-rs`), version 0.1.0 |
| **Status** | Current as of 2026-12-27 |
| **Template** | arc42 |
| **Audience** | Developers and reviewers |

## 1. Introduction and goals

File Manager is a desktop replacement for Windows Explorer, modelled on the Windows 3.11 File
Manager. Each pane shows a folder tree beside the contents of the selected folder. The window can
be split to show two folders at once, which makes dragging files between them and comparing them
easy.

### 1.1 Functional requirements

| ID | Requirement | Main module |
|---|---|---|
| F1 | Show the folder tree and the contents of the selected folder side by side | `panel` |
| F2 | Split the window into two independent panes, side by side or stacked | `app` |
| F3 | Copy and move by drag and drop between lists, trees, drives and pins | `panel`, `app` |
| F4 | Compare the two panes and mark what is missing, newer, older or different | `compare` |
| F5 | Copy, move, delete, rename and create folders, by keyboard, menu or mouse | `app`, `ops` |
| F6 | Ask before mouse operations, deletions and replacing files | `app` |
| F7 | Pin folders above the tree, where they stay in reach | `pins`, `panel` |
| F8 | Offer a Classic (3.11) and a Modern skin, switchable at run time | `theme` |
| F9 | Remember folders, layout, options, skin and pins between runs | `settings` |

### 1.2 Quality goals

Highest priority first, using ISO/IEC 25010 characteristics.

| # | Characteristic | Goal |
|---|---|---|
| 1 | Reliability | Never lose user data silently. Anything that replaces or deletes a file is confirmed by default, or refused. |
| 2 | Interaction capability | Every common action works from the keyboard and with the mouse. A drag shows what it will do before the drop. |
| 3 | Performance efficiency | The window keeps responding during long file operations. |
| 4 | Maintainability | Small modules with one job each. A new skin does not touch the drawing code of the panes. |
| 5 | Flexibility | One executable, with no installer and no runtime to install. |

### 1.3 Stakeholders

| Role | Expects |
|---|---|
| User | A fast, predictable tool that is careful with files |
| Developer | A code base that can be understood and changed one module at a time |

## 2. Constraints

| Constraint | Reason or effect |
|---|---|
| Written in Rust, edition 2024 | Project requirement. `egui` 0.37 needs Rust 1.95 or later. |
| Runs on Windows | Drives, attributes, the Recycle Bin and property sheets are Windows concepts. Built and tested on Windows 11 x64. |
| `egui` runs on one thread and redraws the whole UI each frame | Slow work must leave the UI thread. See [ADR-0003](adr/0003-background-worker-for-file-operations.md). |
| Needs a GPU driver usable by `wgpu` | `eframe` renders through it. |

## 3. Context and scope

```mermaid
flowchart LR
    user(["User"])
    fm["File Manager"]
    fs[("File system<br/>local, removable, network")]
    shell["Windows Shell<br/>file associations, property sheets"]
    bin["Recycle Bin"]
    explorer["Explorer and other programs"]
    cfg[("settings.ini<br/>in %APPDATA%\winfile-rs")]

    user -->|"mouse, keyboard"| fm
    fm -->|"list, copy, move, rename, delete"| fs
    fm -->|"open file, show properties"| shell
    fm -->|"delete"| bin
    explorer -->|"drop files"| fm
    fm <-->|"load, save"| cfg
```

The application makes no network connections of its own. Network drives are reached through Windows
like any other drive.

**Out of scope:** dragging files out to other programs, sharing the clipboard with Explorer,
searching, previews, and reading archives.

| Interface | Used through |
|---|---|
| File system | `std::fs`; `GetLogicalDrives`, `GetDriveTypeW`, `GetVolumeInformationW`, `GetDiskFreeSpaceExW` |
| Open a file with its program | `open` crate |
| Property sheet | `ShellExecuteExW` with the verb `properties` |
| Recycle Bin | `trash` crate |
| Files dropped from outside | `eframe` dropped-file events |

## 4. Solution strategy

| Goal | Approach | Decision |
|---|---|---|
| One executable, own look | Rust with `egui`/`eframe`; every control is drawn by the application | [ADR-0001](adr/0001-rust-and-egui.md) |
| Independent panes | Each pane owns its state and reports what the user asked for as commands | [ADR-0002](adr/0002-panes-emit-commands.md) |
| Responsive window | One background worker per file operation | [ADR-0003](adr/0003-background-worker-for-file-operations.md) |
| Simple, inspectable settings | Text file of `key=value` lines | [ADR-0004](adr/0004-plain-text-settings.md) |
| Interchangeable skins | Drawing code asks for colour roles, not colours | [ADR-0005](adr/0005-skins-as-palettes-of-roles.md) |
| No silent data loss | Replaced items are deleted only after the new one is in place | [ADR-0007](adr/0007-replace-only-after-success.md) |
| Pins always in reach | One shared list, shown above the tree and outside its scroll area | [ADR-0006](adr/0006-pins-shared-and-fixed-above-the-tree.md) |

## 5. Building blocks

### 5.1 Containers

There is one: the process `winfile.exe`. It has a UI thread and, while an operation runs, one
worker thread. Its only stored data is `settings.ini`.

### 5.2 Components

```mermaid
flowchart TD
    main["main<br/>opens the window"]
    app["app<br/>layout, menus, dialogs, command handling"]
    panel["panel<br/>one pane: tree, pins, list, navigation"]
    ops["ops<br/>copy, move, delete on a worker thread"]
    compare["compare<br/>differences between two listings"]
    pins["pins<br/>list of pinned folders"]
    settings["settings<br/>load and save"]
    splitter["splitter<br/>movable dividers"]
    theme["theme<br/>skins, widgets, icons"]
    fsutil["fsutil<br/>drives, listings, paths, formatting"]

    main --> app
    app --> panel
    app --> ops
    app --> compare
    app --> pins
    app --> settings
    app --> splitter
    app --> theme
    panel --> pins
    panel --> compare
    panel --> theme
    panel --> splitter
    splitter --> theme
    panel --> fsutil
    settings --> pins
    settings --> theme
    app --> fsutil
    ops --> fsutil
    compare --> theme
    pins --> fsutil
    theme --> fsutil
```

`compare` and `theme` also use the `Entry` type of `fsutil`. `settings` uses the enums `Split` from
`app` and `ViewMode` from `panel`.

| Module | Responsible for | Must not |
|---|---|---|
| `app` | Window state, both panes, confirmations, running commands, starting jobs | Draw pane contents |
| `panel` | State and drawing of one pane, selection, keyboard navigation | Change files, or know about the other pane |
| `ops` | Changing files on a worker thread, progress, cancelling | Touch the UI, apart from requesting a repaint |
| `compare` | Classifying entries of two listings | Read the disk |
| `pins` | Order, uniqueness, labels and renames of pins | Draw, or read the disk |
| `settings` | Converting settings to and from text, saving safely | Decide when to save |
| `splitter` | Dividing an area in two, dragging the divider | Let contents influence the position |
| `theme` | All colours, fonts, metrics, custom widgets and icons | Hold application state |
| `fsutil` | Windows API calls, listings, path comparison, formatting | Depend on another module |

### 5.3 Main data structures

| Type | Meaning |
|---|---|
| `DirPanel` | One pane: current folder, entries, selection, focus, sort order, history, tree |
| `TreeNode` | A folder in the tree. Children load when it is first expanded. |
| `Entry` | One row of a listing: name, path, size, time, attributes |
| `Cmd` | A request from a pane to the application, such as `Drop`, `Rename` or `Pin` |
| `PendingOp` | A file operation waiting for confirmation |
| `Job` | A running operation: shared progress and a cancel flag |
| `Pins` | Ordered list of pinned folders and whether the section is open |
| `Palette` | The colours and metrics of one skin, named by role |

## 6. Runtime view

### 6.1 One frame

1. Apply a skin change, if one was chosen in the previous frame.
2. Reload visible panes whose folder changed on disk (checked once a second) and the drive list
   (every five seconds).
3. Update the comparison if either listing changed.
4. Handle the keyboard, then files dropped from outside.
5. Draw the menus, toolbar, status bar and panes. Run the commands each pane returned.
6. Draw the drag label, the progress window and any dialog on top.

### 6.2 Dragging a file to another folder

```mermaid
sequenceDiagram
    actor U as User
    participant P as panel
    participant A as app
    participant O as ops worker

    U->>P: drags files over a folder
    P-->>A: folder under the pointer
    A-->>U: label "Move 2 items to docs"
    U->>P: releases the button
    P->>A: Cmd::Drop
    A->>A: choose copy or move
    A-->>U: confirm the mouse operation?
    U->>A: Yes
    A->>A: look for names that already exist
    opt some names exist
        A-->>U: Replace All, Skip Existing or Cancel?
        U->>A: choice
    end
    A->>O: start the job
    loop while running
        O-->>A: progress
        A-->>U: progress window with Cancel
    end
    O-->>A: finished, with any errors
    A->>P: reload both panes
```

Copy or move is chosen in this order: Ctrl copies, Shift moves, the same drive moves, and different
drives copy.

### 6.3 Pinning a folder

```mermaid
sequenceDiagram
    actor U as User
    participant P as panel
    participant A as app
    participant S as settings

    U->>P: drops a folder on "Pinned", or uses the menu or Ctrl+D
    P->>A: Cmd::Pin(path)
    A->>A: add it unless it is already pinned
    A->>S: save now
    Note over A,P: Both panes show the pin in the next frame
```

Dropping on the *Pinned* header pins a folder. Dropping on a *pinned folder* copies or moves into
it, like dropping on the tree. The label beside the pointer says which one will happen.

### 6.4 States of a file operation

```mermaid
stateDiagram-v2
    [*] --> Confirming: confirmation is on
    [*] --> CheckingNames: confirmation is off
    Confirming --> CheckingNames: Yes, copy or move
    Confirming --> Running: Yes, delete
    Confirming --> [*]: No
    CheckingNames --> AskingToReplace: names exist
    CheckingNames --> Running: no names exist
    AskingToReplace --> Running: Replace All or Skip Existing
    AskingToReplace --> [*]: Cancel
    Running --> Finished: done or cancelled
    Finished --> [*]: panes reloaded, errors shown
```

A deletion with confirmation turned off goes straight to *Running*. Only one operation runs at a
time.

## 7. Deployment

`cargo build --release` produces `target\release\winfile.exe`. Copy it anywhere and run it. It needs
no installation or administrator rights. It runs with the rights of the user, so Windows applies its
normal file permissions.

| Item | Location |
|---|---|
| Program | Anywhere |
| Settings | `%APPDATA%\winfile-rs\settings.ini`, created on first save |
| Fonts | Read from `C:\Windows\Fonts`; the font built into `egui` is the fallback |

To uninstall, delete the program and the settings folder.

## 8. Cross-cutting concepts

### 8.1 Skins

`theme` holds one static `Palette` per skin. Drawing code calls `theme::pal()` and picks a role:

| Role | Classic | Modern |
|---|---|---|
| `face` (window chrome) | `#C0C0C0` | `#F7F8FA` |
| `content` (tree and list) | `#FFFFFF` | `#FFFFFF` |
| `accent` | `#000080` | `#0F6CBD` |
| `sel_bg` / `sel_text` | `#000080` / `#FFFFFF` | `#CFE4F7` / `#1B1F24` |
| Row height | 18 | 24 |
| Font | Microsoft Sans Serif | Segoe UI |

Shapes that differ between skins, such as bevels, the +/- box and folder icons, are chosen inside
`theme`. The tree asks which skin is active in one place, because only Classic has branch lines and
only Modern highlights whole rows.

**To add a skin:** add a value to `Skin`, a `Palette`, a case in `theme::apply`, a name in
`settings`, and a choice in the *Options* menu.

The dividers between the panes, and between tree and list, are drawn by `splitter` and not by
`egui`'s resizable panels. Those take on the size of their contents after each frame, so a pane
whose contents do not quite fit grows by itself. Here the position is a share of the window and
changes only when the user drags it. Contents that do not fit are cut off.

### 8.2 Path comparison

Windows paths ignore case, so paths are always compared with `fsutil::same_path` and
`fsutil::is_within`, never with `==`. Both ignore case, trailing backslashes and the direction of
slashes.

### 8.3 Error handling

- Errors that affect a request are shown in a dialog that names the file and the system's reason.
- A failing item does not stop a file operation. Errors are collected and shown at the end, at most
  12 of them.
- Files that cannot be read while listing a folder are left out of the list.
- Settings that cannot be read or saved are ignored, and defaults apply.

### 8.4 Settings

| Key | Values | Default |
|---|---|---|
| `left`, `right` | Folder of each pane | User profile |
| `split` | `single`, `vertical`, `horizontal` | `vertical` |
| `active` | `0`, `1` | `0` |
| `compare`, `show_hidden` | `0`, `1` | `0` |
| `confirm_mouse`, `confirm_delete` | `0`, `1` | `1` |
| `view_left`, `view_right` | `both`, `tree`, `dir` | `both` |
| `skin` | `classic`, `modern` | `classic` |
| `pins_open` | `0`, `1` | `1` |
| `pin` | A folder; one line per pin, in display order | none |

Settings are saved on exit, and at once when a pin or the skin changes. The file is written to a
temporary name and then swapped in, so a crash cannot leave half a file. Unknown keys are ignored,
which lets different versions read each other's files.

### 8.5 Concurrency

The UI thread owns all application state. A worker shares only an `Arc<Mutex<Progress>>` and an
`Arc<AtomicBool>` for cancelling. It never holds the lock while it reads or writes files.

### 8.6 Safety and security

- `unsafe` code is limited to Windows API calls in `fsutil`.
- Opening a file runs it with its associated program, as Explorer does. Programs run without a
  further question from this application.
- Nothing is sent over the network and no usage data is collected.
- `settings.ini` contains folder names in plain text, protected by the permissions of the user
  profile.

### 8.7 Testing

Run the unit tests with `cargo test`. They open no window.

| Area | Checked by |
|---|---|
| Pins: duplicates, order, renames, labels (F7) | Unit tests in `pins` |
| Settings: round trip, old files, damaged files (F9) | Unit tests in `settings` |
| Pinning by drag, menu and keyboard; dropping on pins; both skins; rename protection (F3, F5, F7, F8) | By hand in the running application |
| `ops`: replacing, merging, skipping, failed copies and moves, junctions, name clashes (F3, F5, F6) | Unit tests in `ops`, on real files in a temporary folder. Some lock a file to make an operation fail. |
| Layout: dividers move only when dragged, sizes return after the window was small (F1, F2) | Unit tests in `app`, which run the whole UI without a window |
| `compare` and `fsutil` (F4) | By hand only. Automated tests are missing; see section 11. |
| Moves between two real drives | Not tested. The unit tests cover the same code by blocking the rename. |

## 9. Architecture decisions

| ADR | Decision | Status |
|---|---|---|
| [0001](adr/0001-rust-and-egui.md) | Rust with egui | Accepted |
| [0002](adr/0002-panes-emit-commands.md) | Panes emit commands | Accepted |
| [0003](adr/0003-background-worker-for-file-operations.md) | Background worker for file operations | Accepted |
| [0004](adr/0004-plain-text-settings.md) | Plain-text settings | Accepted |
| [0005](adr/0005-skins-as-palettes-of-roles.md) | Skins as palettes of roles | Accepted |
| [0006](adr/0006-pins-shared-and-fixed-above-the-tree.md) | Pins shared and fixed above the tree | Accepted |
| [0007](adr/0007-replace-only-after-success.md) | Replace only after success | Accepted |

## 10. Quality scenarios

| # | Situation | Expected response | Status |
|---|---|---|---|
| Q1 | The user drops a file where one of that name exists | Nothing is replaced until the user chooses *Replace All* | Met |
| Q2 | The user renames a file to a name that is taken | The rename is refused and both files are unchanged | Met |
| Q3 | The user copies a large folder | The window keeps responding, and *Cancel* takes effect after the current file | Met by design; not measured |
| Q4 | A pinned folder no longer exists | The pin stays, and clicking it explains the problem | Met |
| Q5 | The user opens a settings file from version 0.1.0 before pins existed | All old settings load; pins are empty and the skin is Classic | Met |
| Q6 | A move that replaces a file fails halfway | The old file is back in place and the source is unchanged | Met |
| Q7 | A network drive stops responding while a pane shows it | The window keeps responding | **Not met**; see R1 |

## 11. Risks and technical debt

| ID | Risk or debt | Effect | Possible remedy |
|---|---|---|---|
| R1 | Listing folders and checking for changes happen on the UI thread | A slow or disconnected network drive freezes the window | List folders on a worker |
| R4 | Copying follows links and junctions | A junction pointing to its own parent makes the copy recurse until paths fail | Detect links and copy or skip them |
| R5 | `compare` and `fsutil` have no automated tests | A wrong comparison can go unnoticed | Test them against temporary folders |
| R6 | Two running windows share one settings file | The last one to save wins, so pins added in the other can be lost | Merge on save, or allow one instance |
| R7 | Pins follow renames made in this application only | A folder moved, or renamed elsewhere, leaves a pin that does not open | Update pins after moves too |
| R8 | Tree and list are custom-drawn rows | Screen readers do not get useful names for them | Add accessibility information to each row |
| R9 | A crash or power cut during a replacement can leave a `~winfile-….tmp` item | The old item may be found under that name instead of its own | Look for such items at the next start |

R2 and R3, two ways a failed move could lose files, were resolved by
[ADR-0007](adr/0007-replace-only-after-success.md). Their numbers are not reused.

## 12. Glossary

| Term | Meaning |
|---|---|
| Pane | One directory window: caption, drives, path, tree and list |
| Active pane | The pane that receives keyboard commands |
| Pin | A shortcut to a folder, shown above the tree |
| Skin | A complete visual style: colours, font, metrics and shapes |
| Role | What a colour is used for, such as `accent`, independent of the skin |
| Command (`Cmd`) | A request from a pane that the application carries out |
| Job | A file operation running on the worker thread |
| Junction | A Windows folder that points to another folder |
