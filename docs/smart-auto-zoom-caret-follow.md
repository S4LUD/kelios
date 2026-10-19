# Smart Auto Zoom: caret following

New Windows recordings can use the foreground application's native insertion
caret instead of the mouse position for typing focus. This is automatic when
Smart Auto Zoom is enabled; no extra setting is required.

The capture worker samples caret geometry at most once per 20 ms during input
and for up to 500 ms afterward, allowing an application to publish its updated
caret after the key event. Held editing/navigation keys keep the activity alive.
Only time, normalized position, activity kind and cursor appearance are stored.
No characters, selection contents, control text or window titles are requested.
Caret samples never move or replace the recorded mouse pointer.

The implementation uses Windows `GetGUIThreadInfo` and converts `rcCaret` from
the caret window's client coordinates to screen coordinates with `ClientToScreen`.
It rejects missing/invalid caret rectangles, Kelios-owned foreground windows,
another foreground window during window capture, and positions outside the
capture area. Negative desktop origins are supported. Blink visibility is not
used to enable/disable focus. These are system-state/geometry queries; there is
no COM accessibility-provider call on the cursor or video processing threads.

The zoom keeps the caret inside the middle 60% of the visible frame. Small
character advances keep the same framing. Crossing that safe area recenters the
affected axis using the existing eased pan; line wraps can change both axes.
The origin calculation matches the actual preview/export crop transform.
Preview and export share the generated plan, including timeline speed changes.
Algorithm version 6 refreshes older generated plans; existing pointer-only
recordings remain readable but cannot gain caret locations retroactively.

## Compatibility and verification

During recent typing, a dedicated COM MTA worker queries the focused control
through Windows UI Automation even when native geometry exists. It tries an active TextPattern2
caret, then a collapsed TextPattern selection for older providers. A local range
may be expanded to one character to obtain geometry for an empty insertion range;
this does not change the user's selection. No text/value/name reads, tree walking,
keyboard injection or application accessibility flags are used. Password and
offscreen controls are excluded from this accessibility path.

Validated focused-provider geometry takes priority over the system caret.
Some custom editors expose a fixed internal native caret that is not the visible
insertion point. A native result must not cancel provider requests or overwrite
their result between polls. Brief provider gaps hold the last provider position
for at most the existing 500 ms typing-recency window, measured from its original
request time. Reading a cached result does not renew that deadline. New provider
positions, line wraps, reversals and real returns to a previous position are
accepted immediately; there is no movement-direction heuristic or preview delay.
After that hold expires, native geometry is used if available, otherwise the
existing pointer-based typing fallback applies. Focus/window/process/region
changes and recorder suppression clear the held position and pending responses.

Only one request can be in flight, with no backlog. Connection/transaction
timeouts are 100 ms; samples older than 150 ms from their request are discarded.
The cursor worker never waits for a provider, a result mutex or worker shutdown.
Foreground window, native focus, owning process, capture bounds and cancellation
generation must match before using a reply. Suppression, drawing and recorder
focus invalidate pending results. COM objects remain on their worker and are
released before its apartment shuts down. Provider failures fall back to native
or pointer geometry without stopping recording. These limits apply to external geometry
requests, not to preview FPS or the continuous framing animation.

This remains best-effort: apps must expose a native caret or supported focused
text pattern. Cross-process providers, protected apps, empty/offscreen ranges and
slow providers may still use pointer-based typing. macOS keeps its previous
behavior; its caret field is unavailable. Canvas Smart/Typing controls now report
missing or partial caret metadata explicitly. Existing recordings cannot gain
missing caret movement retroactively.

Offline tests cover negative origins and capture bounds, unavailable/delayed
geometry, held input and idle expiry, geometry-to-event mapping, pointer fallback,
safe-area framing, continuous pans, and saved-project round trips. Desktop
compatibility, mixed-DPI displays and real application typing still require manual
verification; the tests do not start capture or inspect another application.
Synthetic worker tests cover blocked providers, nonblocking result access,
single-flight requests, shutdown and stale-generation/focus/bounds rejection.
Synthetic SAFEARRAY tests cover type, shape and ownership handling.
Source-selection regression tests reproduce a fixed native anchor interrupted by
moving provider positions and 16–32 ms gaps, plus cached-sample expiry, wraps,
reversals, genuine returns and focus/capture changes. Existing recordings with
incorrect caret coordinates are not rewritten: the missing true trajectory
cannot be reconstructed reliably from those coordinates.

## Opt-in geometry diagnostic

The repeated fixed-coordinate issue is not considered verified fixed without
measuring the affected app's output. With the user's explicit approval, run:

```text
cargo run --locked -p kelios-capture --features caret-diagnostics --example caret-diagnostics -- 15
```

Type in the affected app during the 15-second window. The probe does not launch,
restart, click, focus or modify apps. It reports only native/accessibility
coordinates, elapsed time and rejection stage/HRESULT to stdout. It requests no
text, values, names, titles, screenshots or keystrokes, and writes no files. The
duration is bounded to 1–30 seconds, the report channel is bounded, provider calls
run on an MTA worker, and shutdown does not wait for an unresponsive provider.
This tool is behind an explicit feature and is absent from normal app builds.

All UI Automation insertion ranges, including TextPattern2, must have matching
start/end endpoints before geometry is accepted. This prevents non-degenerate
control/selection ranges from being mislabeled as a caret, but does not prove
that any individual application's degenerate range is accurate.

## Native API references

- [GetGUIThreadInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo)
- [GUITHREADINFO caret coordinates](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-guithreadinfo)
- [UI Automation threading](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading)
- [GetCaretRange](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern2-getcaretrange)
- [GetBoundingRectangles and empty ranges](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-getboundingrectangles)
