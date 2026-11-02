# Native analysis service contract

The assistant reads the current project's tracks, captions and registered media
through tools by default. Manual attachments, a caption opt-in checkbox and an
analysis range dialog are not part of the assistant UI. `begin_ai_editor_request`
sends structural context, selected IDs and canonical `playheadTicks` as hints.
It does not automatically send caption text or media pixels.

`inspect_visuals(clip?, asset?, start?, end?, frames)` can inspect any registered
current-project image/video. Selection is optional. A clip uses base-timeline ticks;
an asset without a clip uses source ticks. Images omit times and use `frames: []`.
Video requires an explicit `[start,end)` interval of at most 120 source seconds and
1–8 exact frame timestamps. Trims/speed map natively, and decoded PTS must remain
inside the requested clip/range. No arbitrary path/URL or cross-project access is
accepted. Cache keys include asset, clip/clock and timestamp, so different sources
at the same time cannot reuse each other's pixels.

`get_caption_segments` and `get_transcript` read paginated project caption text
and stored timing on demand, including multiple tracks. The same **Ask for approval
/ Full access** mode governs caption text and image uploads. Ask for approval pauses
before tool results reach the planner; Full access requires the current native
permission epoch and skips the prompt. `reply_ai_visual_approval(requestId,
approvalId, allow)` is a trusted editor command, not an AI tool. It validates request,
revision, provider generation and pending ID. Caption approval is reused only within
that request/revision. Denial blocks further reads of that kind in the message.
Permission prompts expire after 60 seconds. Cancellation and project/provider
changes revoke pending work.

Images are normalized locally, at most 1 MiB each and 4 MiB/eight images per message.
Stills fit a 1024px long edge; video frames fit 960×540. SVG image references are
blocked rather than producing misleading partial images. Source pixels are not
the edited composition, desktop, continuous video or audio. Multimodal JPEG/PNG
parts follow all outstanding tool results in both provider adapters. Known
text-only models keep text editing but do not receive the visual tool.

The commands below are retained compatibility analysis APIs. They are not required
by the assistant's direct read tools and are not exposed as a manual attachment UI.

- `begin_editor_local_analysis(expectedRevision, range, approveLocalAnalysis, approveCloudAudio?)` approves one clip/modality and canonical decimal `[start,end)` timeline range. Modalities: `frames`, `audio`, `transcript`, `transcribe`. Source mapping must remain inside one owned clip/asset and at most 120 source seconds. `transcript_id` and `transcription_model` are optional range fields required for their respective modes. `transcribe` additionally requires explicit cloud approval and a supported profile protocol/key.
- `run_editor_local_analysis(requestId)` consumes the execution request once. Results include revision, timebase, clip/source/timeline ranges, evidence type, limitations, and an opaque evidence ID. Local images are preview data URLs; paths and credentials are absent. Raw audio is sent only by the explicit transcription action.
- `cancel_editor_local_analysis(requestId)` revokes pending/completed authority and cancels owned work. Already transmitted content cannot be recalled.
- `begin_ai_editor_request(..., analysisGrant?)` may consume `{evidence_id, send_frames}` once for the current revision. It accepts no client-supplied evidence replacement. Attached transcript context grants only the reviewed transcript/range. Images are omitted unless explicitly approved. Native/provider errors do not silently retry/fallback or apply changes.

OpenAI-compatible image requests use chat-completion content parts with local JPEG/PNG data URLs; Claude uses native base64 image source blocks. Unknown direct/custom model capability is not guessed from its name. Known catalog text-only models fail before image inference; real image understanding remains a release test. See [OpenAI image input](https://developers.openai.com/api/docs/guides/images-vision) and [Claude image input](https://platform.claude.com/docs/en/build-with-claude/vision).

Transcription uses the selected OpenAI-compatible HTTPS origin and a timestamp-capable user-entered model. Requests are multipart WAV plus `response_format=verbose_json` and `timestamp_granularities[]=word`. A successful text-only transcription is insufficient: bounded word timestamps must reconcile with approved decoded coverage. See [OpenAI timestamped transcription](https://developers.openai.com/api/docs/guides/speech-to-text). Claude audio transcription is unsupported rather than emulated. No model/endpoint fallback or provider SDK is added.

Evidence is observational or explicitly inferred. No silence/mistake/intent/pacing classifier or automatic cut is qualified by these contracts. Local measurements must never be advertised as hearing speech; source frames do not represent camera/effects/caption/drawing composition. All edits remain proposals subject to native validation and the user's selected edit approval policy; Full access does not widen the current-project media boundary or authorize audio uploads.
