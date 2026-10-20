# Generated AI tool capabilities

Capability version: 2. Mutations propose edits only; no Apply/export/filesystem/credentials tools.

| Tool | Access | Scope |
|---|---|---|
| `select_tools` | Read | Choose up to eight registered editing/read tools to expose next round. This never grants context permissions or Apply authority. |
| `get_project` | Read | Read safe project timing/settings; no names or file paths. |
| `get_tracks` | Read | Read a bounded page of track IDs/types/mutes; no names. |
| `get_clips` | Read | Read a bounded page of clips and settings using opaque IDs. |
| `get_assets` | Read | Read registered asset types/timing, never filesystem paths. |
| `get_transcript` | Read | Read only explicitly consented transcript ranges. |
| `get_zooms` | Read | Read bounded source-clock corrections and resolved timeline zoom blocks. Each list explicitly identifies its clock; convert timeline ranges through recording clips before source corrections. |
| `get_drawings` | Read | Read bounded source-clock drawing snapshots from the authorized project asset. |
| `set_zoom` | Propose | Propose a source-clock correction on the original recording. Scale 1000 suppresses overlapping auto blocks; ranges cannot overlap. Cuts/moves/speed follow source mapping. |
| `remove_zoom_override` | Propose | Propose removing a correction and restoring automatic behavior in its source range. |
| `patch_camera` | Propose | Propose camera mask/placement fields on one camera segment; omitted fields and other segments remain unchanged. Rectangular/portrait use none plus explicit placement. |
| `set_drawing_document` | Propose | Propose a complete source-clock drawing document version; replaces drawings for this annotation asset only, never its source file. |
| `reset_drawing_document` | Propose | Propose discarding a project drawing override and restoring its original sidecar. |
| `set_video_adjustment` | Propose | Propose one primary-video enhancement; overlays/camera unchanged. |
| `reset_video_adjustments` | Propose | Propose resetting primary-video enhancements only. |
| `trim_start` | Propose | Propose removing ticks from the selected clip's start; no source deletion. |
| `trim_end` | Propose | Propose removing ticks from the selected clip's end; no source deletion. |
| `split_clip` | Propose | Propose a split at candidate timeline ticks; bind right clip to @alias. |
| `move_clip` | Propose | Propose a bounded signed timeline displacement; primary-track moves ripple. |
| `remove_clip` | Propose | Propose removing a timeline clip, never its source file. |
| `remove_ranges` | Propose | Propose non-overlapping base-timeline ranges; native sorts descending. |
| `set_track_speed` | Propose | Propose whole primary-video-track speed: 250/500/1000/2000/3000 milli. |
| `set_canvas` | Propose | Propose Canvas fields; source resolution retained and output may grow. |
| `set_audio` | Propose | Propose gain/mute on an audio-bearing clip; linear milli gain, not dB. |
| `set_audio_fades` | Propose | Propose supplied fades only; total bounded by clip duration. |
| `set_track_muted` | Propose | Propose project audio-track mute, never recorder capture settings. |
| `place_asset` | Propose | Propose placing an already registered, user-approved asset. |
| `append_asset` | Propose | Propose appending registered media to the primary track. |
| `set_text` | Propose | Propose adding/updating an immutable text element; @alias result reference. |
| `add_shape` | Propose | Propose a native allowlisted shape with a result alias. |
| `patch_element` | Propose | Propose supplied fields on an existing element; omitted fields unchanged. |
| `add_caption` | Propose | Propose a manual caption at candidate timeline ticks. |
| `remove_caption` | Propose | Propose removing a caption only, not linked media. |
| `correct_caption` | Propose | Propose text correction without changing timing. |
| `correct_word` | Propose | Propose correcting a timed word without removing media. |
| `remove_transcript_words` | Propose | Propose cutting linked words/media; require explicit transcript permission. |
| `set_captions_enabled` | Propose | Propose caption-layer visibility. |
| `set_caption_style` | Propose | Propose Box, Outline or Minimal captions. |

## Blocked capabilities

- `audio_polish`: Deterministic loudness/ducking operations are not implemented.
- `transitions`: Explicitly unavailable in the native editor.
- `single_clip_speed`: Not exposed through AI tools. Available manually in the video clip context menu.
- `automatic_transcription`: Model-initiated transcription stays blocked. The reviewed-range native analysis service has no current chat UI; see AI_ANALYSIS_API_CONTRACT.md.
- `primary_crop_transform`: Native-only operations lack verified current manual UI scope.
