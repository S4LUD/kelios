# Preview latency improvements

Camera:

- Compare native raw and compressed camera rates, preferring raw on equal-rate ties. Previously, the existence of any raw mode prevented trying a faster decoded mode.
- Set Media Foundation's [MF_LOW_LATENCY](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-low-latency) attribute on the live source reader.
- Move pixel conversion/resizing to a separate scoped worker. The capture reader continuously replaces one pending sample; processing cannot accumulate a FIFO of old camera frames when recording increases CPU load.
- Release the driver's locked buffer before conversion, preserve aspect/mirror/output dimensions, refresh the delivered format after camera renegotiation, and join the converter on shutdown/error.
- Present the bubble on animation-frame cadence without an extra fixed 16ms sleep or redundant reactive updates on every successful frame.

Display/window picker:

The following CPU-path improvements are now superseded on Windows by [native GPU source previews](NATIVE_GPU_SOURCE_PREVIEWS.md), which have no application FPS cap or pixel-frame IPC. The CPU path remains for macOS.

- Change the 2–6 FPS throttle to 30 FPS for up to four sources, 15 FPS for five to eight, and 8 FPS for larger lists. The existing 24-source cap remains.
- Give each card its own cancellable, single-in-flight update task. No serial wait for every other source followed by a 200ms sleep.
- Skip offscreen card IPC, transfer only new sequences, and keep just one pending capture frame per source. Cached payload storage uses shared ownership instead of copying while holding the cache lock.
- Reuse the sequence-aware camera canvas renderer. Do not clear/reallocate the canvas on every same-sized frame.
- This still uses native capture plus bounded binary RGBA IPC. It is **not** a zero-copy GPU/WebView surface implementation and makes no zero-latency guarantee. Higher picker cadence increases capture work; large lists remain bounded.

Verification: Rust source parsing and whitespace checks passed. Added/updated mode-selection, sequence and preview-rate regression coverage. Builds and tests were not run.

Hardware acceptance pending: measure idle and recording camera latency with effects both off/on; camera switch/Off/On, renegotiation and disconnection; compare recording quality and dropped frames; test display/window tabs, scrolling, many windows and repeated picker open/close. Native GPU presentation is a separate architecture change if this CPU/IPC path remains insufficient.
