# Generated AI tool capabilities

Capability version: 11. Mutations propose edits only. Word sync uses native approval (automatic in Full access); other workflows require a user click. No model-triggered Apply, arbitrary filesystem or credential access.

| Tool | Access | Scope |
|---|---|---|
| `fit_media_to_captions` | Propose | Fit an existing image clip exactly to the first caption's start and last caption's end (omit last for one caption). Supply IDs, no timing arithmetic or word sync. adjust_neighbors=true trims only overlapping neighbor edges without shifting later clips, audio or captions. Touching endpoints are adjacent, not overlap. Never deletes clips; fully covered or linked neighbors fail with a concrete reason. Returns exact changed_clip_timing; finish after validation. |
| `get_editing_skill` | Read | Load a bundled editing playbook by skill ID: timeline_editing, caption_alignment, audio_cleanup, visual_editing, narration or export_preparation. Use the relevant playbook for multi-step edits. Instructions never grant permissions, execute edits or access files. |
| `align_media_to_caption` | Propose | Align existing image clips to quoted phrases in one caption segment. Supply timeline clip IDs and phrases, never timestamps. Native code syncs words under the permission mode if needed, measures cuts and changes only these clips. No deleting clips or rippling other tracks. Unrelated overlaps or ambiguous phrases fail safely. |
| `get_cleanup_candidates` | Read | Analyze a spoken-audio track locally for long quiet gaps and/or repeated transcript phrases. Resolve a microphone/audio/generated-voice track with get_tracks. mode all, quiet_gaps or repeated_phrases; paginate results. Quiet gaps use RNNoise speech likelihood AND amplitude with speech margins; repeated phrases are transcript evidence, not verified audio. No cuts occur. Use for cleanup requests directly, never open a separate Creator panel. |
| `remove_cleanup_candidates` | Propose | Propose removing only candidate IDs returned by this request's cleanup scan. Cuts use ORIGINAL base-project times and preserve linked tracks through native DeleteRange/Undo. Default clean up means conservative long quiet gaps; remove transcript repetitions only when explicitly requested. Never invent candidates or replace this with a Creator workflow. |
| `get_style_presets` | Read | Read a bounded page of saved user style presets, including IDs/names, canvas/caption/camera styling and preferred export quality. These are saved channel styles, distinct from built-in filter presets. |
| `apply_style_preset` | Propose | Propose applying a saved style preset by its ID. Read get_style_presets first. Changes canvas, captions, cursor and camera styling; preserves media, timing and text. Uses normal review/Full access and Undo, without opening Creator controls. |
| `save_style_preset` | Propose | Save the current sandbox style as a named reusable preset ONLY when explicitly requested. Native Ask for approval/Full access governs the write. This creates a preset file, not a timeline edit; it does not apply pending project changes. No path or overwrite argument is accepted. |
| `delete_style_preset` | Propose | Delete one saved style preset by its known ID ONLY when explicitly requested. Native Ask for approval/Full access governs the deletion. Existing projects/media are unchanged. Never delete presets as part of ordinary audio cleanup. |
| `inspect_visuals` | Read | Read requested images or video frames from any registered current-project clip/asset. No manual attachment or selection required. For an image, specify its asset (or clip), frames [], and omit start/end. For video specify its clip (or library asset) and use base-timeline ticks for a clip, or source ticks for a library asset, for a [start,end) interval of at most 120 source seconds and 1–8 exact frame timestamps inside it. This decodes only requested frames; no whole video, audio, desktop or unrelated assets. Use only when the user's editing question needs visual inspection; never on greetings or purely timing/text edits. Up to eight images/frames per message. Never read unrelated footage; choose the exact target/range needed for the user's request. |
| `get_pauses` | Read | Read project-clock holds and output-clock spans. Holds add output time without shifting the base timeline. |
| `get_links` | Read | Read a bounded page of linked timeline-item groups, including caption-segment:<id> selection IDs. |
| `get_filter_presets` | Read | Read the same named filter presets as the manual editor, with exact settings. |
| `get_element_designs` | Read | Read editable text/shape asset IDs and typography without private text. Unspecified design fields are preserved by set_element_design. |
| `get_fonts` | Read | Read a bounded page of installed system font families for text/shape design. |
| `set_element_design` | Propose | Propose creating or editing text/shape content and typography with installed fonts. Existing clip preserves duration/position and unspecified fields; new design requires kind. Text is plain text, not SVG/HTML. Bind the resulting clip to alias. |
| `get_caption_segments` | Read | Read caption IDs, sentence bounds and measured phrase_timing.words when aligned. If phrase_timing.status is word_sync_required, prepare sync_caption_words instead of guessing internal cuts. Text follows the assistant permission mode. |
| `get_narration_guides` | Read | Read narration-guide text and existing start/end in current base-project ticks. Use these endpoints to align media directly. Text follows the existing caption-context permission mode; timings already include audio move/trim/speed. |
| `set_timeline_pause` | Propose | Propose adding/updating a hold by id at base-project ticks. Freezes the composed frame and pauses all audio; adds output time without moving clips. |
| `remove_timeline_pause` | Propose | Propose removing a project-wide hold by its current id. |
| `link_clips` | Propose | Propose linking current media/audio/element IDs or caption-segment:<id> targets for synchronized edits. |
| `unlink_clips` | Propose | Propose unlinking selected timeline items while preserving their positions. |
| `remove_selection` | Propose | Propose removing a mixed selection of clips and caption-segment:<id> targets. Never deletes source files. |
| `transform_selection` | Propose | Propose moving or trimming a selection with its linked items. Signed delta in base timeline ticks. |
| `set_clip_speed` | Propose | Propose primary media clip speed, including still images: 250/500/1000/2000/3000 milli; linked timing follows native rules. |
| `stitch_track` | Propose | Propose closing gaps on the selected supported track using native stitch behavior. |
| `adjust_clip_edge` | Propose | Trim either edge: positive delta_ticks shortens; negative lengthens. Stills may extend beyond source duration. End trims of primary-track images/linked clips ripple later clips natively; do not move them separately. Returns changed candidate timing; saved project is unchanged. |
| `duplicate_video` | Propose | Propose a settings-preserving primary-media copy immediately after the current clip. |
| `duplicate_audio` | Propose | Propose duplicating an audio clip with its trims and settings. |
| `duplicate_element` | Propose | Propose duplicating an image, text, shape or blur overlay. |
| `move_audio_to_track` | Propose | Propose moving an audio clip to an existing compatible track at base-project ticks. |
| `move_element_to_track` | Propose | Propose moving an overlay to an existing compatible track at base-project ticks. |
| `trim_audio_to_video_end` | Propose | Propose trimming an audio clip to the primary media end. |
| `set_crop` | Propose | Propose source crop in basis-point insets (10000 = full dimension); native validation rejects unsupported targets. |
| `set_visual` | Propose | Propose supported clip position, scale and opacity; 1000 = 100%. |
| `set_scoped_adjustment` | Propose | Propose one enhancement on a primary track or a specific clip. Omitted clip selects track ownership. |
| `reset_scoped_adjustments` | Propose | Propose resetting enhancements on exactly one clip or track scope. |
| `set_filter_preset` | Propose | Propose the exact manual-editor preset on a track or clip. Read get_filter_presets to resolve the id. |
| `set_transitions` | Propose | Propose a centered duration-preserving transition on an adjacent cut (both clip IDs) or every cut (neither). kind none removes effects; no added pause. |
| `set_blur_region` | Propose | Propose position, width, height and smooth blur strength on an existing blur element. Position is centered canvas thousandths. Add one with add_shape kind blur first. |
| `set_reels_layout` | Propose | Propose standard, camera-top or camera-bottom portrait layout. Does not by itself change output aspect. |
| `set_canvas_background` | Propose | Propose color, video fill, blurred video or image-pattern canvas background, blur and dim settings. |
| `set_canvas_pattern` | Propose | Propose a repeated background using an already approved project image, or clear it with asset null. |
| `set_canvas_framing` | Propose | Propose Fit/Fill and framing percentages. Fill crops excess picture, not source time. |
| `set_canvas_follow` | Propose | Propose mouse/typing/smart framing from recorded input evidence, or none to disable. Requires actual recorded events. |
| `set_caption_highlight` | Propose | Propose word highlighting and RGB color. Does not fabricate speech timing; request sync_caption_words workflow for alignment. |
| `set_caption_timing` | Propose | Propose caption start/end at base-project ticks, preserving text. |
| `update_caption` | Propose | Propose caption text and start/end together, preserving other captions. |
| `open_editor_workflow` | Workflow | Offer a user-clickable existing editor workflow for voice generation/design/cloning, caption generation/word sync, voice enhancement, imports, video/audio/batch export, history, undo/redo or rename. Cleanup and saved style presets use their direct tools instead; no Creator panel or handoff. Exception: sync_caption_words runs the existing local sync job now, automatically in Full access or after native approval, and returns measured timing for continued edits. Other actions only prepare controls. Voiceover may prefill script/guidance/engine/mode/time and target a caption. clip selects spoken-audio for captions/sync/enhance/export_audio; omit it for other actions. Exports and reference files are chosen locally by the user. |
| `select_tools` | Read | Choose up to eight registered editing/read tools to expose next round. This never grants context permissions or Apply authority. |
| `get_project` | Read | Read safe project timing/settings; no names or file paths. |
| `get_tracks` | Read | Read a bounded page of track IDs/types/mutes; no names. |
| `get_clips` | Read | Read a bounded page of clips and settings using opaque IDs. |
| `get_assets` | Read | Read asset metadata without paths. Defaults to assets placed on tracks; scope library includes unused imports only when needed. Asset IDs/order are never timeline ordinals; use get_clips. |
| `get_transcript` | Read | Read a bounded page of the requested project transcript range. |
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

- `audio_polish`: Automatic multi-track ducking is not a native editor feature. Use gain/fades or enhance_voice with studio mode for supported voice balancing.
