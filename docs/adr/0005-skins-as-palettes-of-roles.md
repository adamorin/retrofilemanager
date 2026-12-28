# ADR-0005: Skins as palettes of roles

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

The first version used constants such as `GRAY` and `NAVY` throughout the drawing code. A second,
modern look was wanted without duplicating that code. A constant like `WHITE` meant different things
in different places, such as list background, text on a selection and bevel highlight, so replacing
its value was not enough.

## Decision

Describe a skin by a `Palette` of roles: `content`, `sel_text`, `accent`, `row_h` and so on. Drawing
code asks for a role and never names a colour. Shapes that differ are chosen inside `theme`. The
current palette is a thread-local value, because all drawing happens on one thread. A change takes
effect at the start of the next frame, so no frame mixes two skins.

Alternatives:

- **Pass the palette to every drawing function.** More explicit, but it adds a parameter to almost
  every function in the UI.
- **A trait with one implementation per skin.** Suits skins that share little. These two share nearly
  all layout and behaviour.

## Consequences

- Another skin with similar shapes, such as a dark one, needs mainly a new palette.
- Classic remains the default and keeps its colours and shapes.
- Row height is no longer a constant and has to be read from the palette.
- The skin is global: two panes cannot use different ones.
