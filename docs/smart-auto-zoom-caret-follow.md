# Smart Auto Zoom: caret following

New Windows recordings can use the foreground application's native insertion
caret instead of the mouse position for typing focus. This is automatic when
Smart Auto Zoom is enabled; no extra setting is required.

The capture worker samples caret geometry at most once per 20 ms during input
and for up to 500 ms afterward, allowing an application to publish its updated
caret after the key event. Held editing/navigation keys keep the activity alive.
Only time, normalized position, activity kind and cursor appearance are stored.
No characters, text selections, control contents or window titles are requested.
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

This is native Windows system-caret support, not universal accessibility-based
tracking. Applications drawing custom carets without exposing `hwndCaret` use the
existing pointer-based typing fallback. No UI Automation/browser integration is
implemented. macOS keeps its previous behavior; its caret field is unavailable.

Offline tests cover negative origins and capture bounds, unavailable/delayed
geometry, held input and idle expiry, geometry-to-event mapping, pointer fallback,
safe-area framing, continuous pans, and saved-project round trips. Desktop
compatibility, mixed-DPI displays and real application typing still require manual
verification; the tests do not start capture or inspect another application.

Native API references:

- [GetGUIThreadInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo)
- [GUITHREADINFO caret coordinates](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-guithreadinfo)
