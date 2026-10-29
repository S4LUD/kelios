# Native analysis service contract

Current UI scope: the Analyze dialog was removed at the user's request.
Ordinary chat sends `analysisGrant: null` and `transcriptGrant: null`.
The following is the retained native service contract, not an advertised chat
feature. No automatic media analysis or transcription is enabled.

Native commands are trusted-main-window only; they are not AI tools. A model cannot grant itself media access, choose a path/URL, start transcription or apply edits.

- `begin_editor_local_analysis(expectedRevision, range, approveLocalAnalysis, approveCloudAudio?)` approves one clip/modality and canonical decimal `[start,end)` timeline range. Modalities: `frames`, `audio`, `transcript`, `transcribe`. Source mapping must remain inside one owned clip/asset and at most 120 source seconds. `transcript_id` and `transcription_model` are optional range fields required for their respective modes. `transcribe` additionally requires explicit cloud approval and a supported profile protocol/key.
- `run_editor_local_analysis(requestId)` consumes the execution request once. Results include revision, timebase, clip/source/timeline ranges, evidence type, limitations, and an opaque evidence ID. Local images are preview data URLs; paths and credentials are absent. Raw audio is sent only by the explicit transcription action.
- `cancel_editor_local_analysis(requestId)` revokes pending/completed authority and cancels owned work. Already transmitted content cannot be recalled.
- `begin_ai_editor_request(..., analysisGrant?)` may consume `{evidence_id, send_frames}` once for the current revision. It accepts no client-supplied evidence replacement. Attached transcript context grants only the reviewed transcript/range. Images are omitted unless explicitly approved. Native/provider errors do not silently retry/fallback or apply changes.

OpenAI-compatible image requests use chat-completion content parts with local JPEG data URLs; Claude uses native base64 image source blocks. Unknown direct/custom model capability is not guessed from its name. Known catalog text-only models fail before image inference; real image understanding remains a release test. See [OpenAI image input](https://developers.openai.com/api/docs/guides/images-vision) and [Claude image input](https://platform.claude.com/docs/en/build-with-claude/vision).

Transcription uses the selected OpenAI-compatible HTTPS origin and a timestamp-capable user-entered model. Requests are multipart WAV plus `response_format=verbose_json` and `timestamp_granularities[]=word`. A successful text-only transcription is insufficient: bounded word timestamps must reconcile with approved decoded coverage. See [OpenAI timestamped transcription](https://developers.openai.com/api/docs/guides/speech-to-text). Claude audio transcription is unsupported rather than emulated. No model/endpoint fallback or provider SDK is added.

Evidence is observational or explicitly inferred. No silence/mistake/intent/pacing classifier or automatic cut is qualified by these contracts. Local measurements must never be advertised as hearing speech; source frames do not represent camera/effects/caption/drawing composition. All edits remain proposals subject to native validation and the user's selected edit approval policy; Full access does not authorize media uploads.
