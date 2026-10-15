# Background-only editor timelines

Deleting the last main-video clip is a normal, non-destructive edit, not a broken-project state.

- Recording-owned microphone, system audio, camera and drawings follow the retained recording clips. Removing the last recording clip removes those linked placements; source files remain untouched.
- Independent media, elements, imported audio, generated voiceovers and caption clips keep their positions, durations and settings.
- The edited duration is the end of the last remaining timeline clip. An empty timeline has zero duration.
- Without a main-video clip, preview renders the selected Canvas background with the normal overlays, caption styling and audio. Elements are not promoted into a main-video slot.
- Playback, seeking and replay use the audio clock when available and the editor clock in silent intervals. Pausing also pauses video overlays. No main-video element is required for the time ruler or playhead to advance.
- Export synthesizes background frames, then uses the existing composition and audio pipeline. Quality limits, native Pro authorization, cancellation, source-file protection and atomic output publication are unchanged.
- Canvas sizing continues to use the retained original recording asset (or the first non-element visual asset for imported projects), not a newly selected element. The project frame rate is unchanged. Reopening resolves the same reference.
- A truly empty editor shows an add-media/Undo prompt and disables playback and export. Native export also rejects it before opening the destination picker. Media or audio can be added again; Undo/Redo restores the complete manifest, including linked placements.

No new IPC arguments or project-schema fields are required. Existing `DeleteClip`, history and export operations retain their authorization/revision boundaries.

Timeline dividers are painted inside each lane underneath the playhead, rather than using a border outside its clipped region. This keeps the playhead continuous across lane boundaries without changing the fixed 56 px / 32 px row heights. Menus and dialogs retain their higher UI layers.

Verification covers model round-trip and independent-track preservation, real FFmpeg output pixels/audio/dimensions/frame rate, empty-export rejection, frontend rendering and source guards. Desktop GPU/fullscreen interaction and packaged-installer checks remain manual qualifications.
