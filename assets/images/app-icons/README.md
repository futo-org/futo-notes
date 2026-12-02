# Selectable mobile app icons

Regenerate platform catalogs, adaptive layers, and iOS picker previews with `just app-icons`.
The generator uses the pinned `sharp` dev dependency and only checked-in sources.
The existing `assets/images/icon.png` and primary iOS catalog are checked in, not generated.

Android launcher icons, the primary included, come from the Android section (`422:42`) of the
Icon page, exported as SVG on 2026-12-02 with only Figma's canvas and section wrapper removed.
Each 1024px frame is the 72dp visible viewport, so a 108dp adaptive layer renders it with 256
units of bleed on every side.

| Source                       | Figma frame          |
| ---------------------------- | -------------------- |
| `android/light-standard.svg` | `422:22` Light       |
| `android/light-reversed.svg` | `422:25` Deep Orange |
| `android/dark-standard.svg`  | `422:28` Dark        |
| `android/dark-reversed.svg`  | `422:31` Amber       |
| `android/futo.svg`           | `422:34` FUTO        |

Scanlines has no Android frame: its mole is scaled to the frames' 640-unit mark.

The four SVGs below feed iOS only. They are original vector assets downloaded on 2026-10-02 from the
[FUTO Notes branding file](https://www.figma.com/design/aRkXaG6PNHotvdR1fnZ4xW/FUTO-Notes---Branding):

| Source               | Figma node |
| -------------------- | ---------- |
| `light-reversed.svg` | `328:581`  |
| `dark-standard.svg`  | `329:972`  |
| `dark-reversed.svg`  | `329:974`  |
| `futo.svg`           | `335:6`    |

Dark / Reversed includes 32px export overflow; generation crops to the original
1024px tile without the outside shadow. Internal gradients and effects remain.

`website-logo.svg` is copied from `futo.tech/src/assets/logos/logo-futonotes.svg`.
`website.png` is the isolated ProjectCard tile captured using Chromium at 64 CSS
pixels and 16× device scale: neutral-blue-800 (`rgb(17,33,43)`) background,
1px neutral-blue-200 (`rgb(207,234,255)`) border at 10%, the orange gradient filling
the inside, and a white 2px / transparent 4px scanline overlay at 9% opacity
with overlay blending. There is no outside glow or outer rounded-square mask.
The source of the mole is `website-logo.svg`, overlaid by the generator. The
composition follows ProjectCard in `src/routes/projects/index.tsx` and
`.scanlines-sm` in `src/styles/styles.css` in the sibling website project;
regeneration never accesses that checkout.

Android themed icons use the FUTO frame's white mole for the five branded choices.
Scanlines uses its white website mole; system tinting can suppress its colors
and texture.

Scanlines retains the stable `website` / `Website` asset identity for saved selections.
iOS picker previews use rounded corners. Android's picker draws each launcher icon itself, in a circle.
