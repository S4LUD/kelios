# Assistant Markdown rendering

Implementation: October 9, 2026. Follow-up verification at the user's explicit
request: native dev startup and the WASM UI build completed successfully after
fixing a removed Comrak option and the sanitizer fragment resolver lifetime.
Dev was stopped after verification. No regression tests, live inference or
interactive Markdown acceptance tests were run. Production acceptance is not
yet certified.

## One standards-based pipeline

Assistant source goes through Comrak's complete CommonMark grammar and GFM
extension bundle, AST processing, and Ammonia's HTML5 sanitizer before the
result reaches the WebView. There are no regular-expression replacements for
individual Markdown markers. User messages remain escaped/plain text.

[Comrak API](https://docs.rs/comrak/latest/comrak/) and
[Ammonia API](https://docs.rs/ammonia/latest/ammonia/struct.Builder.html).

CommonMark/GFM constructs share this path: headings, paragraphs, hard/soft
breaks, emphasis/strong, nested ordered/unordered lists, escapes/entities,
blockquotes, rules, code spans and fenced/indented code, inline/reference links,
images, tables/alignment, strikethrough, task lists and extended autolinks.
Footnotes, heading anchors, alerts, definition lists and superscript/subscript
are enabled as additional documented extensions. Math typesetting, Mermaid
execution and every third-party Markdown dialect are not claimed as implemented.

## Presentation and interactions

- One scoped `.markdown-body` style across light/dark themes, without inherited
  `white-space: pre-wrap` breaking generated HTML layout.
- Code blocks and tables scroll horizontally; long words/links wrap in prose.
- Code copy copies literal text, never executes it. Task markers are disabled.
- Footnote/heading identifiers and fragment destinations are message-namespaced.
- External web/email links open through a native validated command, not by
  navigating the editor WebView. Local-file/script/application schemes and
  embedded credentials are rejected. Mailto attachments are rejected.
- Chat input/composer focus does not alter its border. Button/link keyboard
  focus indicators remain intact.

## Safety boundaries

The sanitizer owns the only `dangerous_inner_html` boundary in this component.
Allowed formatting HTML is supported; scripts/iframes, handlers, executable
URLs, UI-spoofing classes, external style resources and arbitrary CSS are not.
Only text alignment is retained from table cell styles. Inputs, including raw
HTML inputs, are forced to disabled checkboxes. Provider-supplied image tags
cannot cause implicit network requests.

Markdown images become inert placeholders until clicked. Native loading uses
HTTPS only, no redirects/proxies/cookies/authorization/referrer, bounded time
and byte limits, public-IP validation and DNS pinning. Two native loads can be
active; each is limited to 8 MiB and bounded raster dimensions. PNG/JPEG/GIF/WebP
are validated by the image library and returned as data URIs. CSP is unchanged;
no general browser network permission was added. Unsupported/unsafe images show
a fixed error rather than silently fetching local/private resources.

Replies have renderer resource ceilings (64 KiB input, 8192 AST nodes, 512 KiB
generated HTML, 32 images). Over-budget source falls back to bounded inert text.
The normal native model reply limit is smaller than the renderer's byte ceiling.
DOM event handlers, timers and evaluators are released with their owning reply.

## Verification required

- [x] Native dev startup and frontend WASM build both completed successfully.
- [ ] Run Markdown integration tests and native URL/address validation tests.
- [ ] Visually check mixed paragraphs/lists/tables/code/footnotes in both themes,
      maximized/restored windows, and long threads.
- [ ] Check link and fragment navigation, literal code copy, disabled task markers,
      and malformed/incomplete Markdown.
- [ ] Check image click-to-load, private-address/redirect denial, size/dimension
      limits, timeouts, failures, and reply removal during a pending load.
- [ ] Verify untrusted HTML cannot execute code, spoof editor controls, navigate
      to local assets or silently make network requests.
- [ ] Verify typing/focus/hover never changes the chat input's border.
