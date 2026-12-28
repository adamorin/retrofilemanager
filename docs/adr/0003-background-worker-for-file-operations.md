# ADR-0003: Background worker for file operations

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

`egui` draws on one thread. A copy that takes minutes on that thread would freeze the window, with no
progress and no way to cancel.

## Decision

Each copy, move or delete runs on its own thread. It reports through a shared `Progress` value and
stops when a shared cancel flag is set. Only one operation runs at a time, and a progress window
blocks other input meanwhile. All questions are asked before the worker starts.

Alternatives:

- **An async runtime.** File operations are blocking calls, so it would add a dependency and still
  use threads.
- **The shell's `IFileOperation`.** It provides Explorer's own progress and undo, but also Explorer's
  dialogs, which would not match the skins. It remains an option if undo is wanted.

## Consequences

- The window keeps drawing, and cancelling takes effect between files.
- There is no queue: a second operation has to wait.
- Conflicts are decided once for the whole operation, not file by file.
- Listing folders still happens on the UI thread (risk R1 in the [design](../design.md)).
