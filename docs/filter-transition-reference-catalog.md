# Requested filter and transition catalog

Status: filter reference inventory; the 18 transitions are implemented as
Kelios-defined effects in preview/export, not claimed as exact Xiaomi algorithms.
Desktop hardware GPU presentation remains a manual verification step.

All 18 supplied JPG files in `Filters-List-References` were visually inspected.
The 70 labels below preserve the spelling and order visible in those images.
Timestamps identify the source screenshot, not effect IDs. No color transforms
can be recovered exactly from these screenshots alone.

## Filters — 70 verified labels

| Screenshot timestamp | Labels, left to right |
| --- | --- |
| 12-02-29-304 | Positive; Negative; Stroll; Sea breeze |
| 12-02-48-958 | Seascape; Canals; Wistful; Poem |
| 12-03-08-363 | Reversal; Orchid; Parkour; Freehand |
| 12-03-23-398 | Monsoon; Old town; Alley; Lazy day |
| 12-03-38-774 | Scarlet; Vermilion; Teal mist; Ink |
| 12-03-50-918 | Cinematic; Green tea; Hazelnut; Poetry |
| 12-04-03-044 | Nocturne; Amber; Charm; Florescence |
| 12-04-16-270 | Bay; Garrigue; Agave; Momiji |
| 12-04-27-250 | Ash; BBP; Mystery; T&O |
| 12-04-39-954 | Tango; Fantasy; Slumber; Carmen |
| 12-04-51-954 | Summer; Starlight; Sunbeam; Azure |
| 12-05-15-650 | Bud; Original; Holiday; Oxygen |
| 12-05-27-801 | Mint; Nature; Pink; Gourmand |
| 12-05-39-778 | Food; Soda; Mango; Pumpkin |
| 12-05-55-551 | Dusk; Pearl; Lilt; Navy |
| 12-06-08-666 | Clarity; Vivid; Sangria; Lime |
| 12-06-19-290 | Film; Purple; Pastel; Sunshine |
| 12-06-38-517 | Dark mist; White mist |

`Original` is a label in the references. Do not assume that named preset is
the neutral/reset transform. Preserve an unambiguous no-filter reset separately.
Existing Kelios presets with matching names must not silently stand in for
reference-matched transforms without comparison.

## Transitions — 18 user-specified names

1. Overlap
2. Black Flash
3. White Flash
4. Blur
5. Gauss
6. Move Left
7. Move Right
8. Move Up
9. Move Down
10. Erase
11. Swipe Left
12. Swipe Right
13. Swipe Up
14. Swipe Down
15. Zoom In
16. Zoom Out
17. Swirl In
18. Swirl Out

These are not verified Xiaomi transition algorithms. Kelios uses a horizontal
nine-tap blur for Blur, a 25-tap Gaussian-weighted kernel for Gauss, and a
center-out horizontal reveal for Erase. Move pushes both clips; Swipe reveals
the stationary incoming clip over the stationary outgoing clip. Zoom blends
center-scaled clips; Swirl adds a radius-weighted twist to those zooms.
Black/White Flash pass through their respective solid color at the cut.

The saved legacy keys `fade`, `dip_to_black`, and `slide_left` are retained and
display as Overlap, Black Flash, and Move Left. New kinds have explicit keys,
not fallback substitutions. Schema 21 protects manifests containing new kinds
from being opened by older apps; schemas 2–20 migrate without rewriting media.

## Fidelity and release requirements

- Keep verified labels separate from implementation and verification status.
- Exact matching requires authorized LUTs/effect specifications or adequate
  unfiltered/filtered source pairs; thumbnail labels alone are insufficient.
- Reference-matched approximations require explicit agreement and must not be
  described as Xiaomi's original processing.
- Do not expose inert preset buttons or substitute indistinguishable transforms.
- Every released effect must work in both live preview and native export, with
  consistent scope, timing, Undo/Redo, save/reopen and reset behavior.
- Do not reuse the supplied example photographs as shipped app assets without
  establishing rights to distribute them.
