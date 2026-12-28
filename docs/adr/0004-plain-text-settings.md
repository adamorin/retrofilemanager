# ADR-0004: Plain-text settings

- **Status:** Accepted
- **Date:** 2026-11-29, extended 2026-12-27

## Context

A few values have to survive a restart: folders, layout, options and, since 2026-12-27, the skin and
pinned folders.

## Decision

Store them as `key=value` lines in `%APPDATA%\winfile-rs\settings.ini`. A list is stored by repeating
its key, one line per item. Unknown keys and damaged lines are ignored. The file is written to a
temporary name and then swapped in.

Alternatives: the registry, which is harder to inspect, copy and delete, or JSON through `serde`,
which adds a dependency for about a dozen values.

## Consequences

- Users can read, edit, back up and delete the file.
- Older and newer versions can read each other's files. An older version drops keys it does not know
  when it saves.
- Values cannot contain line breaks. Windows does not allow them in paths, so this is no limit today.
- Nested data would need a different format.
