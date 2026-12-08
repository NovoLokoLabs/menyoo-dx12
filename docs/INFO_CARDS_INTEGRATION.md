# Full portrait cards: maintainer integration

Selecting a vehicle or weapon should show its complete information portrait
beside the menu, instead of squeezing it into the existing 320x180 thumbnail.
The pack has 600 vehicle and 207 weapon PNGs and stays entirely offline.

## Scope on current main

This branch is updated to the v3.3.0 public tree. It does not restore removed
core source, replace the maintainer's binaries, or add spawn/loadout definitions.
The public SDK v2 does not expose image drawing and highlighted-item callbacks,
so an addon cannot reproduce the complete automatic layout on its own.
The maintainer must adapt the renderer/selection integration in the private core
(or expose equivalent supported SDK hooks).

The former working implementation remains reviewable in the PR history:
[pre-closed-core implementation at d6e5276](https://github.com/NovoLokoLabs/menyoo-dx12/commit/d6e5276b828ee65dcc3380bb0f0ec38dda7811de).
Its changes to `src/previews.rs`, `src/render.rs` and `src/trainer.rs` are a
reference for lookup, layout and selected-item wiring. Those obsolete files
are deliberately absent from the final tree so they do not conflict with the
current core removal. This reference is not a patch claimed to apply to v3.3.0.

## Requested behavior

- Use the highlighted vehicle/weapon's display name and model/item hash, including
  upstream unique entries. No spawn or inventory calls are needed to show a card.
- Resolve exact slug first, exact hash second, indexed alias third. Vehicles use
  16 hex digits; weapons use 8. Optional `0x` prefixes are accepted.
- Canonical indexed aliases compare lowercase alphanumeric tokens sorted without
  punctuation. Ignore conflicting aliases; reject path traversal and non-basename
  entries. Index targets must be local PNG files under their own category folder.
- Render at 320x512 on the 1920x1080 UI canvas, fit to visible screen bounds,
  support Classic/Modern styles and menus on either side. Preserve aspect ratio
  for these supplied portrait assets. Keep all text in the PNG readable.
- Use the existing preview setting and bounded decoded-image LRU/negative cache.
  Reload indexes and image/miss caches with Ctrl+F7. Preserve existing controller
  shortcuts; ordinary F7 remains the user's game/menu binding.
- A missing, malformed or ambiguous card falls back to the existing exact-item
  thumbnail. Never substitute another item's statistics or generic category art.
  Ped, prop and weather previews keep their current behavior.

## Assets and packaging

Stage `assets/Cards` as `menyooStuff/Cards` in the release and installer. This
branch adds only optional-folder staging to the public installer, reusing its
literal-path copy helper. Private release packaging must include the folder too.
The importer, reviewed aliases and weapon-rendering tools remain under `scripts/`.
No Python or network access is needed by players once the PNG pack is prepared.

Artwork attribution and limitations are in `assets/Cards/README.txt`. Weapon
portraits omit prices; unverified variant damage and inferred firing actions
remain qualified in `weapon-details.json`. Card values are reference material,
not live game statistics. Withdrawn incomplete online artwork stays withdrawn.

## Acceptance checks for the maintainer's build

1. Browse known vehicle and weapon entries with a controller: the full portrait
   changes automatically with the highlight in Classic and Modern layouts.
2. Check both menu sides, 1080p and 4K, short/long lists and screen-edge placement.
3. Verify unique upstream entries match aliases when available; missing variants
   retain the exact-item preview without borrowing a different card.
4. Corrupt/remove a PNG, add a traversal or conflicting alias, then reload. The
   menu remains usable and incorrect paths/cards are not selected.
5. Confirm repeated frames do not reread images; bounded caches stay bounded and
   Ctrl+F7 reload updates edited files and previously missing cards.
6. Install into a path containing spaces/brackets with personal settings and
   controller bindings present. Preserve those settings and verify offline use.

## Validation of this contribution

On 8 December 2026 all 807 PNGs decoded, 1,198 vehicle and 392 weapon aliases
resolved to existing PNG basenames with no duplicate alias keys, and all 599
vehicle / 207 weapon supplied reference names matched. These are asset/lookup
checks, not a claim of full-card support in the current closed-core release.
The previous open-core renderer had local tests and inspected rendered outputs;
those historical results are not current v3.3.0 runtime validation.
