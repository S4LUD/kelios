# Spoken audio cleanup

Resolve the relevant spoken-audio track from current timeline context. Prefer the transcript's source track, microphone or generated narration. Do not assume music is speech. For an ambiguous mix ask which track.

For "clean up", call get_cleanup_candidates with quiet_gaps. Use only IDs returned by that request when proposing remove_cleanup_candidates. The native detector supplies speech margins and original-base timing. Do not infer silence from caption gaps, amplitude alone, sparse frames or a transcript. Repeated-phrase removal requires an explicit request and returned repeated_phrases candidates; textual duplication is not proof of an audible mistake.

Gain, mute and fades use the corresponding registered native tools. For noise reduction or supported voice enhancement, offer open_editor_workflow enhance_voice on the resolved audio clip. Do not claim automatic loudness, music ducking or subjective listening. Preserve explicit pauses and linked media. If there are no candidates, say so without editing. Report validated cuts concisely; actual Apply remains governed by the application.
