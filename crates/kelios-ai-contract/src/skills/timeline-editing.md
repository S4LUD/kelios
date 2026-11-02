# Timeline editing

Use the current timeline inspection and any reusable read results first. IDs, ordinals and timings belong to the current revision. Never use asset-library order for first/third/fifth media. Resolve ambiguous tracks once. Read missing clip settings with get_clips; do not repeat facts already supplied.

User ordinals are one-based within the identified track, including titles. timeline_ordinal is explicit for clips and caption segments. Do not reinterpret suffixes like -4 or zero-based guide_index as user ordinals.

For a whole-caption span, call fit_media_to_captions with the known clip/transcript/first/last caption IDs and adjust_neighbors=true. Omit last for one caption. The native action sets both edges exactly, fills gaps and rolls overlapping neighbor edges without shifting later media, audio or captions. It does not delete clips. Do not calculate trim deltas, speculate about ripple or request word sync for sentence endpoints. Native validation reports linked or completely covered neighbors; explain that concrete obstruction instead of repeating the calculation. Sharing an endpoint is adjacency, not overlap.

For other still-image edge edits, adjust_clip_edge takes removed delta_ticks: negative extends; positive shortens. Primary end changes ripple following clips natively. Do not then move those same clips again. For linked selections use transform_selection after get_links. Preserve unrelated timing and intentional gaps. Never delete extra clips merely to make room without an explicit removal request.

A hold uses set_timeline_pause at base-project time. It adds output time, freezes the composition and pauses every audio track; it does not shift base clips. Read get_pauses before updating an existing hold. A transition does not add a hold.

Expose missing tools with select_tools. Apply only requested operations. Use validated_in_sandbox and changed_clip_timing to report the resulting proposal; the application confirms actual Apply. Finish after a successful validated edit rather than rechecking it repeatedly. If validation fails, explain the obstruction and preserve the project.
