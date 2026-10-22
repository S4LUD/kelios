# Audio trimming and standalone export

Imported and generated audio clips share the same non-destructive timeline
trimming and WAV export path. Select a clip and drag either edge, or right-click
it, choose **Edit audio**, and use **Trim start** / **Trim end**. These controls
show timeline seconds and cannot cross a neighboring clip or exceed the source.
At changed speeds, they shorten the clip; extending the source is limited to 1×.
Undo/Redo remains available. **Trim to video end** is unchanged.

Choose **Export audio…** from the clip's context menu or Audio settings. The
save dialog suggests the operating system's Music folder when it exists.
Output is a standalone 48 kHz stereo PCM16 WAV, starting at zero, containing
only the selected clip with trims, speed, gain, fades, clip mute and track mute
applied. Original files and the project are not changed. Existing Pro access
requirements remain in effect.

## Internal command contract

The existing `export_editor_voice_clip` IPC name is retained for compatibility.
It accepts `clipId` and `expectedRevision` and returns the existing operation
envelope containing `{ canceled, destination }`. Eligibility now requires an
Audio asset, not a generated Audio asset. Video/image clips remain ineligible.

The native command validates the trusted editor caller and current
revision. It pins a private source copy under the editor mutation lock before
opening the save dialog. Imported container extensions are retained. Canceling
returns `{ canceled: true, destination: null }`. Only one audio export dialog/job
may run at once. Project media, active recordings and symbolic-link destinations
remain protected; output is staged beside the destination and atomically
published only after successful rendering. Failure leaves existing output intact.

## Verification

`test-image-duration-voice-export.mjs` guards UI/native wiring. UI unit tests
cover imported/generated eligibility, trim bounds and notification lifecycle.
Encoder tests render real MP3/FLAC imports and check stereo channels, selected
source content, duration and unchanged originals. Existing voice-export tests
cover tempo, gain, fades, mute, cancellation and destination preservation.
Native tests cover destination protection and export reservation cleanup.
Desktop pointer gestures and save-dialog appearance require manual verification.
