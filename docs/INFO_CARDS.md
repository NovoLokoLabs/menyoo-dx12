# Vehicle and weapon information cards

Optional portrait PNGs can replace the floating thumbnail for an individual
vehicle or weapon. A card can contain a picture, manufacturer, class, seats,
stats, price and variant badges: those details are part of the PNG, not values
read from or written to the game. The feature makes no additional game calls.

The bundled pack contains 599 vehicle cards and 207 weapon cards. The source
installer copies `assets/Cards` into `menyooStuff/Cards`. For manual installation,
copy that folder yourself. Turn on **Show Item Preview PNGs** to display them.

An additional 68 exact online model references (47 vehicles, 21 weapon/tool
items) are included under `Cards/online`. These fill image gaps without
inventing prices, damage ratings or performance bars. Source URLs and model
names are recorded in `assets/Cards/online-sources.json`; the UI labels these
as model references. Some source renders have incomplete textures.

Enable **Settings > Show Item Preview PNGs**, then place local cards under:

```text
menyooStuff/
  Cards/
    vehicles/<item_slug>.png
    weapons/<item_slug>.png
```

Use the item's displayed name in lowercase, replacing runs of punctuation or
spaces with one underscore (for example, `Example Sports Car` becomes
`example_sports_car.png`). Alternatively, use the item's 16-digit hexadecimal
model hash (weapons use an 8-digit item hash), with an optional `0x` prefix. Hash names are preferable when
display names are duplicated. Exact name takes precedence over hash.

Packs can also provide a UTF-8 `index.txt` in each kind's folder:

```text
example_sports_car=card_example.png
```

The index matches names without regard to word order or punctuation. Conflicting
aliases are omitted rather than choosing a potentially wrong card. Indexed
filenames must be PNG basenames, not paths. Exact slug and hash files take
precedence over the index. Indexes are cached and reload with Ctrl+F7.

`scripts/import-info-cards.py` imports existing `vehicle-cards.ini` and
`weapon-cards.ini` packs, deduplicates their PNGs, and writes these indexes.
After importing, run `scripts/update-card-aliases.py` to apply the reviewed
name corrections in `aliases.json`. `scripts/download-online-cards.py` can
rebuild the online image pack (Pillow is required for preparation only).

Use 8-bit RGB or RGBA PNGs, ideally 360x576 or 320x512. Cards render at 320x512
on the 1920x1080 UI canvas, beside the menu, with their height clamped to the
screen. Both Classic and Modern styles support them. Other aspect ratios are
resized to fit these dimensions.

Cards never fall back to a category or `default.png`, since another item's
stats could be misleading. Missing or invalid cards retain the existing
320x180 exact-item preview behavior. Decorative vehicle/weapon category art
is no longer used as a picture of the selected item. Ped, prop and weather
previews are unchanged.
Cards use the existing bounded LRU and negative-miss cache; repeated rendering
does not reread PNGs. Press **Ctrl+F7** after adding or replacing files.

See `assets/Cards/README.txt` for the bundled pack's provenance and limitations.
Card values are informational and are not verified gameplay stats.


### Weapon combat details

All 207 supplied weapon portraits omit prices. `assets/Cards/weapon-details.json`
contains the reviewable display data. Run `python scripts/render-weapon-details.py`
with Pillow and Windows Segoe UI fonts to redraw the details below the existing
artwork without changing the artwork.

The Mic Scripts [weapon data reference](https://six.mics.dev/weapons/stats)
provides base damage for matched weapons. Shotguns use damage per pellet.
Unique variants display their base model's damage with an explicit warning;
variant damage has not been verified. Unmatched cards retain the supplied
pack's clearly labeled /10 rating rather than presenting it as hit damage.
Fire modes are populated only when explicitly described by the source. Burst
length and RPM remain unverified. Real-life inspirations come from the supplied
pack and do not determine the game's firing mode. Each matched row records its
individual source URL. This is reference data, not a live damage measurement.
