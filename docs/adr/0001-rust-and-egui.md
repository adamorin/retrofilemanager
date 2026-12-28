# ADR-0001: Rust with egui

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

The application must be written in Rust, look like the Windows 3.11 File Manager, and ship as a
single program. Windows no longer draws 3.11-style controls, so most of the look has to be drawn by
the application whichever toolkit it uses.

## Decision

Use `egui` through `eframe`. It redraws the UI from application state every frame, and lets the
application paint any shape.

Alternatives:

- **Native controls through `windows-rs`.** Closest to the platform, with full accessibility, but
  each control would need owner-drawing and much more `unsafe` code.
- **A web view, such as Tauri.** Styling is easy, but it adds a second language and depends on the
  WebView2 runtime.

## Consequences

- The look is fully under our control, which later made skins cheap ([ADR-0005](0005-skins-as-palettes-of-roles.md)).
- UI state is ordinary Rust data. There are no callbacks to keep in step.
- Standard Windows behaviour has to be built by hand. Dragging files out to other programs and good
  screen reader support are still missing.
- `egui` changes its API between releases, so updates need work.
