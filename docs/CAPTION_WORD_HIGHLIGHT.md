# Audio-synced caption words

In Captions (or caption settings), turn on **Word highlight**, choose a color,
then **Sync words to audio…**. Select the matching spoken-audio track. Install
the existing optional caption pack if needed, run sync, review, and apply word
timing. Existing caption text is never replaced by this action. Automatic
English captions also retain measured word timing when each segment maps to
one source clip. Highlighting is off by default for old and new projects.

## First-version support and limitations

- Synchronization uses the verified local English Parakeet recognizer already
  shipped as an optional download. No new runtime/model is bundled or downloaded
  implicitly. It is recognition followed by strict script matching, not a new
  multilingual forced-alignment engine.
- This synchronizes English narration from Kokoro, VoxCPM2 or imported audio.
  VoxCPM2's multilingual synthesis does **not** make this English caption engine
  multilingual. Japanese, Russian and Tagalog alignment are not supported by this
  version. The UI/native command state that restriction explicitly.
- Words must match the recognized speech (ignoring case and attached punctuation).
  Missing, extra or differently recognized words reject the complete sync without
  modifying captions. A caption crossing multiple audio clips must be split at
  that boundary first. Difficult speech, number spelling, background music and
  non-speech caption annotations can require text correction or shorter captions.
- Generated voiceovers use the same explicit sync action after generation; word
  alignment is not silently added to voice generation or required for synthesis.

## Timing and rendering

Schema 30 saves highlight settings and a separate map of measured source-word
intervals, immutable audio asset/clip identity, caption text and UTF-8 text ranges.
Legacy SRT/manual word timings are **estimated**, never implicitly trusted as
speech evidence. Source timing survives saving, Undo/Redo and supported audio
movement, trimming and retiming. Caption display duration never stretches the
measured words. Muting the linked track/clip suppresses its word highlight.

Text corrections, replaced/missing audio or splitting the linked clip produce
**outdated** timing and plain captions until synced again. Removing a caption
retires its sync metadata. Importing a transcript clears previous word sync.

Preview follows the existing playback clock (including seeking), with DOM
updates only when rendered text/active range changes. It inserts escaped text
nodes, not HTML. Export uses the same source-to-timeline intervals, applying
escaped ASS color overrides without changing font, size or layout. Preview and
ASS use centisecond boundaries. Silent gaps retain plain text; there is no
independent animation timer or guessed fill between word boundaries.

## Background command contract

The existing `begin_editor_captions` command adds optional `syncWords` (default
false), preserving its `trackId` and `expectedRevision` arguments. Existing
status/cancel/apply commands and operation envelopes are reused. Sync results
remain native-owned until publication. The selected audio, caption snapshot and
revision are immutable for the job. Trusted editor and Pro checks are enforced
natively; publication rechecks access, project ownership, revision, cancellation
and exact text matching, then persists one atomic history transaction.

Closing the sync dialog keeps the task alive at editor scope, with a reopen
indicator, elapsed time and section progress. Cancel terminates inference through
the existing cooperative cancellation path. Ready timing must be applied or
discarded before another caption job replaces it. Changing the project revision
invalidates the result; closing the editor cancels it. No audio/text is uploaded.

## Verification

Project tests cover measured-versus-estimated/stale timing, source mapping,
silence, punctuation, display-only extension, bounds, schema migration, save/load
and rejected language/text matches. Encoder tests render all caption styles with
real FFmpeg/libass and verify active-word color, silent gaps, left-to-right
advancement and stable glyph positions. The optional native
`real_recognition_words_survive_caption_sync_save_and_seek` test runs the verified
local model on its bundled speech fixture and checks persistence/seek boundaries
without altering the fixture. `test-caption-word-highlight.mjs` checks UI, command
ownership and lifecycle wiring. Live WebView interaction remains manual QA.
