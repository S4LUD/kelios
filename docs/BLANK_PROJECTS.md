# Create a project without recording

Open **Projects → New project**. Kelios immediately saves an **Untitled project**
in its existing Videos/Kelios Recordings library and opens the editor with Media
ready to import. Rename it using the project title. It can be closed and reopened
before adding any media. There is no camera, screen capture or placeholder video.

Start with imported video or images, audio/voiceover, or text and shapes. Import
media and add it to the timeline using the existing controls. A new project starts
at 30 fps with zero timeline duration; its first clip establishes duration.
Elements added first start at their normal three-second length. Exports without
a visual reference use a 1920×1080 canvas, adjusted by the selected quality preset
and canvas aspect. Completely empty timelines cannot be exported.

## Local command contract

`create_editor_project` is a local Tauri command with no user arguments. It returns
the existing `{ ok, data, error }` operation envelope, with the canonical saved
project path as `data`. Only the trusted main window can create projects; creation
is rejected while capture is starting, recording or saving. No network API exists.

The native worker chooses a fresh UUID directory under the existing library,
exclusively reserves it, validates/encodes the manifest, flushes it to disk, then
atomically publishes `project.json` without replacing an existing file. Failure
cleanup removes only its empty reserved folder, never recursively deletes a path,
and cannot alter existing projects. Creation does not replace the editor session.
The frontend guards duplicate clicks and uses the normal project-opening flow.

This uses the existing schema and revision, autosave, recovery, import and history
contracts. Empty projects have a real, empty main-video track. No source asset ID
or fake recording is assigned. Library sorting includes the manifest timestamp,
so new projects appear first even before they contain media.

Checks cover manifest round-trips, exclusive creation/reopening, failure safety,
first image/video/audio/element placement, empty-timeline bounds, and real FFmpeg
exports without a recorded source. OS interaction and full packaged-app acceptance
remain separate from these automated checks.

Empty-preview playback reconciliation writes only changed clock state. This
prevents a zero-duration session from repeatedly publishing stopped playback and
refreshing its preview session, which would otherwise starve input and leave the
opening shell visible. Duration shrinkage still stops and clamps playback;
growing the timeline permits playback again. An initial library refresh preserves
opening errors when returning to Projects.

`cargo test -p kelios-ui duration_tests` exercises the reactive feedback path and
empty/shrinking/growing timelines. The optional full-bundle browser test runs with
`node scripts/test-empty-project-opening.mjs <web-public-directory>` after a UI
build (requires Playwright and installed Edge; `KELIOS_PLAYWRIGHT_MODULE` may point
to a local Playwright installation). It mounts the actual WASM app, clicks New
project and editor controls, waits through session polling, reopens the project,
then verifies failed-open recovery and retry. Native commands are in-memory test
doubles; it does not write to the user's project library or verify native sizing.
