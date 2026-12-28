# ADR-0007: Replace only after success

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

The first version deleted an existing item before moving the new one into its place, and copied
straight over existing files. If the move or copy then failed, the old item was already gone or
damaged, although the user had agreed only to swap it for the new one.

## Decision

Nothing is deleted until its replacement is complete.

- **Copying a file** writes to a temporary name in the destination folder and then renames it into
  place.
- **Moving onto an existing item** renames the old item to a temporary name, moves the new one, and
  then deletes the old one. If the move fails or is cancelled, the old item is put back.
- **Moving by copying**, between drives or when merging folders, deletes the source only if every
  entry in it was read and copied.
- An operation is refused if the source and the item it would replace are the same, or one contains
  the other. Links and junctions are resolved before this check.
- If two sources have the same name, only the first is copied or moved. The other is reported.

Alternative: send replaced items to the Recycle Bin. That would also allow undo, but network and
many removable drives have no Recycle Bin, so it cannot be the only protection.

## Consequences

- A failed or cancelled operation leaves the old item or the new one, never neither.
- Replacing a file needs free space for both versions for a short time.
- A replaced file gets the permissions of its folder, not those of the old file.
- If the program or computer stops in the middle, an item named `~winfile-….tmp` can remain. It is
  either an unfinished copy or the old item that was set aside.
- After *Replace All* succeeds, the old item is gone for good, as before.
