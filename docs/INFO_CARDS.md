# Vehicle and weapon information cards

Optional portrait PNGs can replace the floating thumbnail for an individual
vehicle or weapon. A card can contain a picture, manufacturer, class, seats,
stats, price and variant badges: those details are part of the PNG, not values
read from or written to the game. The feature makes no additional game calls.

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
model/item hash, with an optional `0x` prefix. Hash names are preferable when
display names are duplicated. Exact name takes precedence over hash.

Use 8-bit RGB or RGBA PNGs, ideally 360x576 or 320x512. Cards render at 320x512
on the 1920x1080 UI canvas, beside the menu, with their height clamped to the
screen. Both Classic and Modern styles support them. Other aspect ratios are
resized to fit these dimensions.

Cards never fall back to a category or `default.png`, since another item's
stats could be misleading. Missing or invalid cards retain the existing
320x180 preview behavior. Ped, prop and weather previews are unchanged.
Cards use the existing bounded LRU and negative-miss cache; repeated rendering
does not reread PNGs. Press **Ctrl+F7** after adding or replacing files.

No pictures, extracted game assets, or third-party databases are bundled with
this feature. Pack authors should document their data sources, credit image
creators, and distribute only content they are permitted to share. Card values
are informational and are not verified gameplay stats.
