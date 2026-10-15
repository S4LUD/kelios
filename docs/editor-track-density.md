# Adaptive editor density

Compact tracks are a presentation mode, separate from minimize and expand.
The toolbar's Compact track layout toggle controls it without changing saved
project data, selection, playback, clip timing, or export.

Restored windows default to compact (208px timeline, 36px editable rows, 24px
recorded stems). Maximized windows default to the existing normal layout.
Manual overrides are remembered independently for restored/maximized windows
for this editor session; switching window states does not erase either choice.
Leaving and reopening the editor restores the automatic defaults.

The native window-chrome attribute drives state changes, including OS gestures,
not a viewport-width guess. A deduplicated MutationObserver follows that attribute
and is disconnected when the editor unmounts. Track density is unchanged by
ordinary window resizing within the same maximize state.

The side rail uses shorter labeled buttons in restored/short windows. Back and
AI/Creator/Export stay outside the scrollable central tools list. Short windows
can scroll the tools without scrolling Export offscreen. Narrow timeline toolbars
wrap to two rows without dropping controls; minimized height reserves both rows.

Tests cover independent defaults/overrides, native state notifications and cleanup,
plus layout wiring. Installed-app visual geometry and pointer QA remain manual.
