# ADR-0006: Pins shared and fixed above the tree

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

Users want shortcuts to folders at the top of the tree, as in Explorer's Quick access. Here there can
be two trees, and a tree scrolls by itself to show the current folder.

## Decision

- There is one list of pins, shared by both panes and saved at once when it changes.
- The section sits above the tree and does not scroll with it. It uses at most 45% of the available
  height, then scrolls by itself. It can be folded.
- Dropping on the header pins a folder. Dropping on a pin copies or moves into that folder.
- Clicking a pin gives the keyboard focus to the contents list, so that Delete does not act on the
  pinned folder.
- Whether a pinned folder exists is checked only when it is clicked. Checking every frame could stall
  the window on a sleeping network drive.

Alternatives: pins as nodes inside the tree, which would scroll out of sight, or a list per pane,
which would have to be maintained twice.

## Consequences

- Pins are always one click away in both panes, at the cost of some height for the tree.
- A pin to a missing folder looks normal until it is clicked. It is kept, because its drive may come
  back.
- Pins follow renames made in this application, but not moves or changes made elsewhere.
