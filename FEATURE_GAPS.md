# Kelios Major Feature Gaps

Kelios already supports screen recording, microphone and system audio,
camera capture, camera background effects, cursor-focused zoom, MP4/MKV
output, and configurable frame rates. The following table captures the
largest gaps between the current product and leading recorder/presenter
tools.

| Area | Kelios now | Leading products |
| --- | --- | --- |
| Capture target | Display, region, and application-window selection on Windows and macOS | Browser-tab capture |
| Recording controls | Cancelable countdown, synchronized start/pause/resume/stop, a capture-excluded live output monitor, and capture-excluded screen drawing tools | Restart, rewind, and re-record |
| Camera composition | Camera can be baked in or exported as a separate synchronized track | Scene presets and non-destructive repositioning after recording |
| Audio | Microphone and system audio can be mixed or exported as synchronized WAV stems; imported music, voiceovers, and sound effects support waveforms, timeline placement, volume, and fades; microphone supports local AI noise removal, leveling, and studio enhancement | Acoustic echo cancellation, ducking, and a built-in licensed sound library |
| Editor foundation | Versioned multi-track project schema, synchronized source clips, vector annotation tracks, and timeline viewer | Transcript editing and deterministic export |
| AI-assisted editing | Not implemented | Plain-language edit requests converted into reviewable and reversible timeline operations |
| Sound effects | Not implemented | Built-in and custom sound libraries with manual or AI-assisted placement |
| Stickers | Not implemented | Built-in and custom sticker libraries with manual or AI-assisted placement and animation |
| Zoom | Non-destructive Auto-Zoom from clicks, typing activity, and cursor motion; deterministic editor/export rendering | Manual Auto-Zoom block editing |
| Cursor styling | Rendered cursor and click ripple | Smoothing, scaling, hiding, click sounds, and editable cursor sections |
| Captions and translation | Not implemented | Automatic transcription, editable multilingual captions, AI translation, selectable display language, and SRT/VTT export |
| AI voice and dubbing | Not implemented | Stock AI voices, consent-based personal voices, transcript corrections, generated narration, and translated dubbing |
| Teleprompter | Not implemented | Script display, voice following, speed, size, width, mirror mode, and speaker notes |
| AI cleanup | Not implemented | Silence, filler-word, mistake, and repeated-take detection |
| AI metadata | Not implemented | Titles, summaries, chapters, action items, and generated documentation |
| Output design | Screen-sized recording | Canvas backgrounds, padding, device frames, and aspect-ratio presets |
| Sharing | Local files | Instant links, embeds, comments, reactions, analytics, and calls to action |
| Platforms | Windows and macOS 13+ | Browser and sometimes mobile |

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

## Editor Feature Plan

| Category | Feature | Planned behavior | AI role |
| --- | --- | --- | --- |
| Editor foundation | Multi-track timeline | **Implemented:** Versioned synchronized tracks for screen, camera, microphone, system audio, annotations, captions, sound effects, stickers, and generated voices; combined recordings reopen as screen plus mixed-audio lanes; audio waveforms and editor metadata are cached persistently | Use the shared timeline as the source for every suggested edit |
| Editor foundation | Core editing tools | **Implemented:** Select clips and apply validated, non-destructive trim, playhead split, crop, stitch/close-gap, visual composition, opacity, mute, and volume operations; visual clips support magnetic reordering, ripple deletion, visible cut boundaries, and edited-sequence preview playback while audio clips remain freely positioned so gaps represent silence; the timeline supports playhead-centered zoom, horizontal scrolling, adaptive millisecond labels, and frame-snapped seeking | Apply the same structured project operations without modifying original media |
| Editor foundation | Safe editing workflow | **Implemented:** Preview, atomic autosave, bounded per-project undo/redo, recovery from the newest valid manifest backup, and background deterministic-timeline MP4 export with progress, cancellation, output validation, and atomic publication | Make every AI operation visible, reproducible, and reversible |
| Editor foundation | Transcript editing | **Implemented:** Import timed SRT/VTT transcripts, edit linked words and sentences, seek from transcript timing, and remove a word or sentence through validated synchronized ripple edits with autosave and undo/redo | Text corrections remain transcript metadata; explicit transcript deletions use the shared deterministic timeline operation |
| Editor foundation | Imported media and audio | **Implemented:** Copy user-imported videos, images, music, voiceovers, and sound effects into project-owned storage; retain a reusable library; place assets at the playhead on dedicated non-destructive tracks; render thumbnails and waveforms; preview and export visual overlays, volume, mute, and fades; preserve every operation in autosave and history | Imported assets use the same deterministic timeline operations as recorded sources |
| Editor foundation | Elements | **Implemented:** Import image elements or add built-in shapes and stickers; position, scale, rotate, fade, and animate them on an Elements track | Future assistance can select from the same explicit element operations |
| Editor foundation | Transitions | **Deferred:** Hidden from the editor and disabled in preview, export, and editor mutations until the interaction and rendering quality are redesigned | Revisit only after the manual transition workflow is production-ready |
| AI editing assistant | Plain-language commands | Accept editing requests written in the user's natural language | Translate requests into structured edit operations |
| AI editing assistant | Edit-plan review | Show proposed changes before applying them, with approve, adjust, reject, and undo actions | Explain what will change and wait for user approval |
| AI editing assistant | Recording cleanup | Detect mistakes, repeated takes, filler words, silence, and unnecessary pauses | Suggest removals without applying destructive changes automatically |
| AI editing assistant | Context awareness | Analyze transcript meaning, scenes, cursor activity, clicks, and existing timeline content | Recommend cuts, emphasis, effects, stickers, and other contextual edits |
| Sound effects | Asset library | Include built-in effects and support user-imported sound files | Search only approved library assets when making suggestions |
| Sound effects | Track controls | Support timing, trim, volume, fades, looping, and audio ducking | Set editable starting values appropriate to the scene |
| Sound effects | Assisted placement | Let users place effects manually or accept contextual recommendations | Suggest or place effects at transcript, click, transition, or scene events |
| Sound effects | Asset metadata | Preserve names, sources, tags, licensing, and attribution notes | Use tags and metadata without losing ownership information |
| Stickers | Asset library | Include built-in stickers and support user-imported sticker files | Search only the user's library or assets generated for the project |
| Stickers | Composition controls | Support timing, position, scale, rotation, animation, and entrance/exit behavior | Set editable placement and animation values |
| Stickers | Assisted placement | Let users place stickers manually or accept contextual recommendations | Suggest stickers based on spoken content or screen activity |
| Translation and captions | Language detection | Detect the spoken language while preserving the original transcript as the source of truth | Identify source language and translation requirements |
| Translation and captions | Multilingual tracks | Generate and edit multiple translated caption tracks | Translate while retaining meaning, timing, and speaker labels |
| Translation and captions | Display language | Let users choose which language appears in the editor and final video | Generate the selected display-language track |
| Translation and captions | Caption export | Burn a selected language into video or export SRT/VTT files per language | Format translated captions for each export target |
| Translation and captions | Regeneration safety | Preserve source links and manually corrected segments | Regenerate translations without overwriting approved user edits |
| AI voice and dubbing | Stock voices | Offer a curated set of AI narration voices as the first milestone | Generate speech from approved editor text |
| AI voice and dubbing | Speech repair | Replace corrected words or sentences and generate missing narration, intros, or outros | Match timing and delivery without requiring a complete re-recording |
| AI voice and dubbing | Translated dubbing | Generate speech from an approved translated transcript and output language | Create synchronized translated voice segments |
| AI voice and dubbing | Generated voice tracks | Store every generated segment on a separate editable audio track | Never overwrite the original microphone recording |
| AI voice and dubbing | Voice controls | Support preview, regeneration, pronunciation, speed, emotion, volume, and synchronization | Produce alternative takes from user-controlled parameters |
| AI voice and dubbing | Original voice mixing | Optionally mute or duck the original voice beneath generated speech | Recommend editable mixing values |
| AI voice and dubbing | Personal voices | Require explicit consent, voice-ownership verification, secure sample/model storage, and synthetic-voice labels | Create and use a personal voice profile only after verification |

## Architecture Requirement

Serious editing and AI layout features require camera and audio sources to
remain separate instead of being permanently baked into the screen recording.
A future Kelios project should preserve screen video, camera video,
microphone audio, system audio, cursor/click events, the presenter script,
transcript metadata, annotations, sound effects, and stickers as independent synchronized
assets. The project manifest should store asset references and deterministic,
non-destructive edit operations so manual and AI edits share the same undoable
pipeline and can be reproduced during export. Transcript and caption tracks
should also record their language, source track, translation status, timing,
and user-edited segments.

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
