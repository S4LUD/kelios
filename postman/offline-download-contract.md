# Binary artifact download contract

These are static artifact GETs, not a Kelios web service. Production URLs and
SHA-256 identities come from reviewed, compiled lock files. No arbitrary URL,
executable, header or filesystem path is accepted from the webview.

The Postman simulation models:

- `GET /file`: `200`, exact binary body; `Range: bytes=N-` returns `206` with
  `Content-Range: bytes N-(total-1)/total`, or `416` when beyond the object.
- `/ignore-range`: a server returning full `200` despite Range; client restarts
  the file instead of appending.
- `/bad-range`: inconsistent `206`; client must reject.
- `/missing`, `/error`: `404`/`503`, including a non-JSON proxy error body.
- `/corrupt`: a successful status with bytes that fail the pinned checksum.
- `/oversize`: response advertises an excessive body length.
- `/slow`: no headers for five seconds, for cancellation/timeout verification.

Only checksum-verified files are extracted/activated. Interrupted partial files
are retained under a content-hash cache key and revalidated on retry; completed
cache files are reused, not blindly trusted. Corrupt cache files are discarded.
Verified caches are removed only after atomic installation succeeds.

The simulation has no upstream-owner mock: the CLI was signed out and these
cases follow HTTP semantics rather than invented provider JSON APIs. Local
Rust tests exercise the real reqwest downloader against this simulation.
