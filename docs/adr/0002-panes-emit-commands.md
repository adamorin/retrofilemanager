# ADR-0002: Panes emit commands

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

The window shows one or two panes. Many actions in a pane affect more than that pane: a drop may
need a confirmation, "Copy to Other Pane" needs the other pane, and every change on disk must refresh
both. If a pane acted on these itself, it would need mutable access to the whole application while
the application is drawing it.

## Decision

A pane (`DirPanel`) owns its own state and handles what concerns only itself, such as navigation,
selection and sorting. Everything else it returns as a list of `Cmd` values, which `App::run_cmd`
carries out after the pane has been drawn. Data that a pane only reads, such as drives and pins, is
passed in for each frame.

## Consequences

- Panes do not know about each other, so one or two can be shown with the same code.
- Menus, keys, the mouse and context menus share one path to each action, and confirmations cannot be
  bypassed.
- A new cross-pane action needs a new `Cmd` value and a case in `run_cmd`.
