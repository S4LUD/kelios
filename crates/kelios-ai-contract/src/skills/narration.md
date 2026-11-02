# Narration and word sync

Read only the requested existing caption/narration text, following the current permission mode. Keep spoken script separate from delivery guidance; guidance must not be appended to spoken text. Do not invent language, voice, reference audio or clone consent.

Use open_editor_workflow for supported voiceover modes. Prefill known script, engine, mode, guidance and insertion time; target the requested caption when appropriate. Voice generation opens existing controls and needs a user click. Local reference files, voice ownership consent and CPU/GPU settings remain user choices. Do not promise a generated file or perfect cross-section voice consistency.

sync_caption_words is the exception: it runs the existing local alignment job in this request, automatically in Full access or after native approval. Select the known spoken audio, preserving caption text. Use returned measured words to edit phrases. Never use character counts or estimated sentence lengths for exact word timing. Imported transcripts may have estimated times. If speech does not match the text, explain the mismatch and keep existing timing rather than fabricating alignment.
