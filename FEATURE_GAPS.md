# Kelios Major Feature Gaps

Kelios already supports screen recording, microphone and system audio,
camera capture, camera background effects, cursor-focused zoom, MP4/MKV
output, and configurable frame rates. The following table captures the
largest gaps between the current product and leading recorder/presenter
tools.

| Area | Kelios now | Leading products |
| --- | --- | --- |
| Capture target | Display/region selection on Windows and macOS; application windows on Windows | Browser-tab capture and application-window selection on macOS |
| Recording controls | Cancelable countdown and synchronized start, pause, resume, and stop | Restart, rewind, and re-record |
| Camera composition | Camera can be baked in or exported as a separate synchronized track | Scene presets and non-destructive repositioning after recording |
| Audio | Microphone and system audio can be mixed or exported as synchronized WAV stems; microphone supports local AI noise removal, leveling, and studio enhancement | Acoustic echo cancellation and per-track post-production controls |
| Editing | No editor | Trim, split, crop, stitch, timeline editing, and transcript editing |
| Zoom | Live cursor-following zoom | Editable automatic zooms based on clicks and cursor activity |
| Cursor styling | Rendered cursor and click ripple | Smoothing, scaling, hiding, click sounds, and editable cursor sections |
| Captions | Not implemented | Automatic transcription, editable captions, and SRT/VTT export |
| Teleprompter | Not implemented | Script display, voice following, speed, size, width, mirror mode, and speaker notes |
| AI cleanup | Not implemented | Silence, filler-word, mistake, and repeated-take detection |
| AI metadata | Not implemented | Titles, summaries, chapters, action items, and generated documentation |
| Output design | Screen-sized recording | Canvas backgrounds, padding, device frames, and aspect-ratio presets |
| Sharing | Local files | Instant links, embeds, comments, reactions, analytics, and calls to action |
| Platforms | Windows; macOS display recording beta | Full macOS parity, browser, and sometimes mobile |

## Product Direction

Kelios should prioritize a local-first presenter workflow instead of trying
to reproduce every cloud collaboration feature immediately:

1. Recording recovery and interrupted-finalization hardening.
2. A capture-excluded teleprompter with manual and automatic scrolling.
3. Local voice-following, script generation, and script coaching.
4. Non-destructive camera layout and per-source audio controls.
5. Local transcription, captions, and non-destructive AI cleanup.
6. Editable zooms, cursor effects, layouts, and export presets.
7. Sharing and collaboration features when product demand justifies them.

## Architecture Requirement

Serious editing and AI layout features require camera and audio sources to
remain separate instead of being permanently baked into the screen recording.
A future Kelios project should preserve screen video, camera video,
microphone audio, system audio, cursor/click events, the presenter script,
and transcript metadata as independent synchronized assets.

## Reference Products

- [Loom screen recorder](https://www.loom.com/screen-recorder)
- [Loom AI](https://www.loom.com/ai)
- [Screen Studio guide](https://preview.screen.studio/guide)
- [Screen Studio local captions](https://preview.screen.studio/guide/captions)
- [Tella editing features](https://www.tella.tv/help/editing/edit-a-video)
- [Tella feature changelog](https://www.tella.tv/docs/changelog)
- [Descript teleprompter](https://www.descript.com/tools/teleprompter)
- [Riverside AI](https://riverside.com/ai)
- [Riverside editor](https://riverside.com/video-editor)
