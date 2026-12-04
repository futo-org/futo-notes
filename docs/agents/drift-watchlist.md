# Drift watchlist

`scripts/drift-registry.json` indexes the permitted duplicates (one concept file each under
`scripts/drift-registry/`); `just check-drift` is deny-by-default. `unlocked` means nothing but you
keeps the copies in sync: touch all of them in one commit and say so.

The `notes-root-triplet` entry is the intentional dev/prod split (M3). Note sort order is owned only by
the Rust store; shells splice engine-reported positions verbatim (ADR-0001), so never add a shell
comparator or final-id heuristic.

Edit a concept in its own file; a new concept needs its file listed in the index. Run `just format`
after programmatic JSON edits and never reconstruct the whole registry for one concept.
