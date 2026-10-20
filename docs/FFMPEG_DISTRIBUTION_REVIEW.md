# FFmpeg distribution review — October 10, 2026

Status: technical provenance/packaging review completed; **Windows public
redistribution source closure remains unresolved**. This is not legal advice
or a decision to relicense Kelios. No codec, binary, application license or
published release was changed.

## Verified Windows facts

- Downloaded the provider's immutable 8.1.1 full-build archive and checked its
  published GitHub SHA-256: `5df9759304b5714cc99ff46af8a73d83217a51726524516ffb25501e754a5873`.
- The extracted ffmpeg.exe exactly matches the bundled sidecar:
  `09948d4cdd0650da6ff5a87577469f2a218dc2615ae379f8f734d24c49de0f73`.
- Binary license/build configuration and upstream README agree on GPLv3,
  static linking and enabled GPL components. There is no --enable-nonfree
  flag. The vendor documents its builds as GPLv3, not LGPL-only.
  [Build distributor](https://www.gyan.dev/ffmpeg/builds/).
- Provider release metadata identifies FFmpeg commit
  `239f2c733de417201d7ad3b3b8b0d9b63285b2b1`.
  [Exact provider release](https://github.com/GyanD/codexffmpeg/releases/tag/8.1.1),
  [upstream commit](https://github.com/FFmpeg/FFmpeg/commit/239f2c733de417201d7ad3b3b8b0d9b63285b2b1).
- Preserved the provider's full GPL license and README/build/library-version
  metadata in platform-specific packaged resources, with pinned hashes in
  `FFmpeg-Windows-PROVENANCE.json`. Text hashes normalize CRLF to LF.

## Source gap — not solved by adding a license notice

The provider archive contains binaries, documentation and license text, not
verified complete source/build materials for all static components. Its README
lists many non-release snapshots and even `openal-soft latest`. The FFmpeg
core commit alone cannot establish exact third-party source/patch/build closure.

GPLv3 section 6 addresses conveying object code with corresponding source;
the definition includes relevant build/install materials. Section 5 also
distinguishes an aggregate from a combined work. See the packaged GPL text
and [GNU GPLv3](https://www.gnu.org/licenses/gpl-3.0.html).
FFmpeg's own guidance stresses matching sources to distributed binaries and
reviewing external libraries: [FFmpeg legal information](https://ffmpeg.org/legal.html).

Kelios invokes FFmpeg as a separate executable through normal CLI/media pipes,
not linked libav libraries. That technical fact does not itself certify legal
separation, patent rights or distribution compliance. The application's license
is unchanged; no automatic claim that Kelios must be GPL is made.

Next required action: obtain and verify the provider's complete matching
source/build materials (including static libraries, patches and licenses), or
approve a separately built, reproducible FFmpeg with its corresponding source
bundle and rerun codec/export qualification. Do not invent a written source
offer or use only a link to unrelated/latest source. No email/issue was sent,
no public source hosting was configured, and no replacement binary was built.

## macOS packaging correction

The macOS preparation script previously overwrote the shared Windows GPL file
with LGPL text and removed its checksum-verified source when its temporary
directory was cleaned. It now writes `FFmpeg-macOS-LGPL-2.1.txt`, checks the
actual binary license output, and retains a source package containing:

- the exact checksum-verified FFmpeg source tarball;
- the actual build script, configure output and LGPL license;
- the unsigned sidecar's hash (signing changes file bytes);
- hashes of all supplied source-package files.

The manual macOS build workflow uploads a source archive for **each**
architecture alongside its DMG as Actions artifacts; missing architecture-specific
source artifacts stop upload. It does not create GitHub Releases or tags.
Official 9.0.1 source was downloaded locally and
matches the pre-existing pin
`cf38e0e28c7e5605942c4a77755349b0145804a397af37eb1fb4c77cb237f635`.
No macOS build/sign/notarization or GitHub workflow was executed on this Windows
host. These are source-checked pipeline corrections, not passed macOS release QA.

## Verification and release handling

`node scripts/test-ffmpeg-distribution.mjs` passes: binary/text hashes, exact
version/license/core commit, CRLF stability, forbidden paths, changed hashes,
and fail-closed publication behavior, plus macOS source/publish wiring guards.

`node scripts/verify-ffmpeg-distribution.mjs --audit` reports verified provenance
but publicationReady=false. `--release` deliberately exits 1 for the current
Windows source gap; even a changed manifest flag cannot fabricate certification.
Run this check before a Windows public release. The manual Windows installer
build also requires it before an explicitly requested artifact upload; uploads
are off by default. No GitHub-release publisher exists. This does not enforce
approval across arbitrary external publishing tools.

New resource files require a new package build before they appear in an
installer. Earlier QA installer hashes remain historical and must not be
presented as containing these new notices.
