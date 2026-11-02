# Caption and phrase alignment

Resolve media from current get_clips.timeline_ordinal or the supplied timeline inspection, per track. Titles count. Do not read unused assets or infer media order from asset IDs. Use get_caption_segments only for missing caption text or measured phrase timing; get_narration_guides is an alternative for existing whole narration spans.

For whole captions, use fit_media_to_captions, not phrase alignment: clip, transcript, first caption ID, optional last caption ID and adjust_neighbors=true. Ordinals are one-based, using timeline_ordinal for captions too. The native edit handles both edges and neighboring overlap; do not reason repeatedly about arithmetic or hypothetical ripple. No measured words are required. Trust changed_clip_timing and finish after validation.

For images assigned to parts of one spoken sentence, call align_media_to_caption with the known track/transcript/segment and clip-to-quoted-phrase pairs. Example: third image -> "Nico was a kind boy who loved playing with his friends", fourth -> "eating sweet mangoes", fifth -> "and helping his mother in their little garden". Send phrases, never guessed internal timestamps. Native code resolves punctuation and measures cuts. Do not remove other images, clear the range or proportionally divide sentence duration.

When measured words are missing, the alignment tool runs sync_caption_words under the current permission mode and continues. Full access proceeds automatically; Ask for approval waits. If speech/text mismatch or ambiguous phrases prevent alignment, report that failure rather than invent timing. Existing media boundaries and subtitle estimates are not word-level speech evidence.

For whole captions, use exact existing endpoints without word sync. For text corrections preserve other captions and timing unless explicitly asked. Word highlighting requires measured word sync, not merely enabling set_caption_highlight. Caption style changes may be global; follow the schema scope.
