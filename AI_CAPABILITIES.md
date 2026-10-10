# AI capability inventory — Phase 0 source audit

Date: October 8, 2026. This is a specification, not an executable registry.

October 9 provider/chat update: the current source supports multiple local model
profiles, OpenAI/Anthropic/OpenRouter/compatible transport adapters and bounded
conversational follow-ups. See `AI_MODEL_PROFILES.md` for the current source scope
and required release acceptance. This does not mark later phases complete.

Phase 2 update, October 9, 2026: the executable local tool registry is now
implemented in `crates/kelios-ai-contract`. See `AI_TOOL_CAPABILITIES.md` for
its generated inventory and `AI_PHASE_2_PROGRESS.md` for tested scope and
remaining work. This Phase 0 audit is preserved as the original scope record;
this describes the original Phase 2 scope, not today's UI state.

**Phase 4 now wires explicit instruction editing to the Assistant UI.** The
local registry is capability version 2 with 38 tools, including shared
zoom/camera/drawing operations and bounded tool selection. New live-model/
packaged editing qualification remains open; Phase 3 confirmed connectivity,
not instruction quality. The original Phase 2 registry had 37 tools.
The historical table below preserves the Phase 0 findings; its old blocked
entries are superseded by `AI_TOOL_CAPABILITIES.md` and the tested scope in
`AI_PHASE_2_PROGRESS.md`. It does not establish live production-ready AI access.

## Evidence and status vocabulary

- **UI candidate**: a current manual editor control and mutation foundation were found.
- **Native-only**: an operation exists, but matching calls from the inspected editor UI were not found.
- **Passive**: recorded/source-derived content is rendered, not exposed as a complete editor mutation API.
- **Blocked**: missing shared operation, explicitly unavailable functionality, or missing analysis/transaction contract.
- **User-only**: user navigation/output action, not a model-executable tool.
- Export evidence below is automated native export evidence. Existing-editor desktop preview/audio acceptance was subsequently passed through user release-build testing, confirmed October 9, 2026; see `AI_ACCEPTANCE_RESULTS.md`. Reverify affected capabilities after AI implementation. No independent agent GPU comparison is claimed.

Core evidence: `crates/kelios-project/src/lib.rs`, `edits.rs`, `validation.rs`.
UI evidence: `editor_tools_panel.rs`, `editor_video_adjustments.rs`, `editor_timeline.rs`, `editor_timeline_support.rs`, `editor_timeline_tracks.rs`, `editor_preview.rs`, `editor_commands.rs` under `src/app/features/editor/`.

## Timeline and media

| Control/behavior | Scope and foundation | Status | Required AI gate / automated evidence |
|---|---|---|---|
| Import video/images | Native file chooser; imports into authorized project/cache assets | User-only file selection | Never expose arbitrary paths; already-approved imported IDs become eligible |
| Add imported media at playhead | `AddAssetToTimeline` | UI candidate | Opaque asset ID, explicit timeline position, batch staging |
| Append media to video track | `AppendAssetToVideoTrack` | UI candidate | Imported video audio remains attached; image-first reference framing test |
| Split selected clip | `Split` at playhead | UI candidate | Deterministic result references; source/camera/audio timing tests |
| Drag/reorder clip | `Move` | UI candidate | Exact ripple/destination contract; linked-sidecar model tests |
| Drag clip edges | `TrimStart`, `TrimEnd` | UI candidate | Timing/fades bounds; batch final-state validation |
| Delete selected clip | `DeleteClip` | UI candidate | Removes timeline item only, never source file; review ripple effects |
| Remove transcript word/sentence range | `DeleteTranscriptWords` | UI candidate | Caption versus linked-media deletion must be explicit |
| Direct arbitrary range removal | `DeleteRange` | Native-only | Define range selection/review affordance; no found direct button in inspected UI |
| Close gaps | `StitchTrack` | Native-only | Supported track kinds and user-visible contract required |
| Whole video-track speed | `SetTrackSpeed` | UI candidate | Exactly 0.25x/0.5x/1x/2x/3x; imported audio + recording sidecars tests |
| Single-clip speed | `SetClipSpeed` | Excluded | User explicitly chose whole-track-only speed |
| Primary crop | `SetCrop` | Native-only | No current UI call found; define scope/coordinates before exposing |
| Primary transform/opacity | `SetVisual` | Native-only | Drawing-transform export test is partial evidence, not full UI coverage |

## Canvas and enhancements

| Control | Current scope/bounds | Status | Evidence / gate |
|---|---|---|---|
| Canvas aspect | Source, 16:9, 1:1, 9:16; project-wide | UI candidate | Nine real export pixel comparisons preserve source geometry/detail |
| Canvas background | RGB color, no remote background asset | UI candidate | Background/padding export test; report final dimensions |
| Canvas padding | 0–20%, shorter-side percentage | UI candidate | All aspect/padding levels tested; output expands, no extra resampling |
| Exposure | Primary video track, -100..100 normalized current units | UI candidate | Shared LUT + real export adjustment tests |
| Brightness | Primary video track, -100..100 | UI candidate | Same; no implicit change to other properties |
| Contrast | Primary video track, -100..100 | UI candidate | Same |
| Saturation | Primary video track, -100..100 | UI candidate | Same |
| Vibrance | Primary video track, -100..100 | UI candidate | Same |
| Warmth | Primary video track, -100..100; not Kelvin | UI candidate | Same |
| Tint | Primary video track, -100..100 | UI candidate | Same |
| Highlights | Primary video track, -100..100 | UI candidate | Same |
| Shadows | Primary video track, -100..100 | UI candidate | Same |
| Sharpness | Primary video track, 0..100 | UI candidate | Real output + flat-region preservation test |
| Fade | Primary video track, 0..100; appearance, not clip transition | UI candidate | Real output adjustment tests |
| Grain | Primary video track, 0..100 | UI candidate | Quantized source-sized texture; GPU parity pending |
| Vignette | Primary video track, 0..100 | UI candidate | Source-sized texture; GPU parity pending |
| Individual/reset-all adjustments | `SetVideoAdjustment` / `ResetVideoAdjustments` | UI candidate | Reset modifies only enhancement state |

Enhancements do not automatically modify camera, captions, drawings, or image/text overlays. The adapter must preserve this distinction.

## Audio

| Control | Foundation | Status | Evidence / gate |
|---|---|---|---|
| Imported audio/music | Native user file chooser | User-only selection | Approved assets only; no arbitrary model path |
| Place/move/trim audio | Registered audio clip timing operations | UI candidate | Faded imported-audio export tests |
| Clip volume | `SetAudio`; UI 0–200%, model validation up to 400% | UI candidate | Expose UI range initially; >100% audio signal tests; distinguish linear gain from dB |
| Clip mute | `SetAudio`, where audio-bearing target is valid | Candidate | Includes companion imported-video audio; avoid unsupported silent visual clips |
| Fade in/out | `PatchAudioFades`, bounded by clip duration and combined fades | UI candidate | Faded/tempo audio tests; field-specific patches |
| Mic/system toggles | `SetTrackMuted`, timeline stacked audio controls | UI candidate | Independent source ownership; never toggle recorder capture inputs |
| Imported-video soundtrack | Companion metadata + owning video clip clock | Derived candidate | Follows video cuts/speed/mute; delayed audible signal test |
| Loudness balancing | No shared operation found | Blocked | Implement deterministic manual audio feature + preview/export + history |
| Music ducking | No shared operation found | Blocked | Same; measured envelopes/timing required |

Core audio bounds are not permission to expose gain settings wider than the visible UI. A later range expansion needs an explicit product decision and clipping safeguards.

## Captions and transcript editing

| Control | Foundation | Status | Evidence / gate |
|---|---|---|---|
| Import SRT/VTT | Native picker and bounded parser | User-only file selection | Direct approved analysis-result path still needed |
| Add timed caption | `AddCaption`, optional playhead timing | UI candidate | Overlap/time/text validation + actual caption export |
| Correct caption/word text | `SetTranscriptSegmentText`, `SetTranscriptWordText` | UI candidate | Preserve associated timing; no implied deletion of media |
| Remove manual caption | `RemoveCaption` | UI candidate | Different operation from transcript-linked cut |
| Remove linked words/media | `DeleteTranscriptWords` | UI candidate | User reviews actual ranges and ripple behavior |
| Show/hide caption layer | `SetCaptionsEnabled` | UI candidate | Imported transcript is not automatically shown as captions |
| Caption style | Box, Outline, Minimal via `SetCaptionStyle` | UI candidate | Font/Unicode/escaping/live-style parity still requires desktop tests |
| Automatic transcription | No completed provider/local engine found | Blocked | Modality support, consent, actual transcript, timestamp reconciliation |

## Elements, camera, cursor, drawings, zoom

| Control/content | Foundation | Status | Evidence / gate |
|---|---|---|---|
| Import image element | Native picker + element library | User-only selection | Approved asset IDs only |
| Add title/label text | `create_editor_element(kind=text)` | UI candidate | Native text escaped before rendering; immutable generated PNG; batch staging needed |
| Update text | Same command with selected text clip | UI candidate | New asset version already generated; single Undo and coordinator integration required |
| Add supported shape | `create_editor_element` with native allowlisted kind | UI candidate | No arbitrary SVG/HTML/remote image tool |
| Move/resize element | Preview drag + `PatchElementVisual` | UI candidate | Width/crop/anchor export tests |
| Scale/opacity/rotation | Selected element controls | UI candidate | Rotation/geometry tests; native normalized coordinate contract |
| Entrance/exit animation | Supported element animations | UI candidate | Animated element export test; not a clip transition |
| Recorded camera position/shape history | Linked camera clips, masks/composition | Passive | Recorded movement/all-three-shapes export tests exist |
| Edit camera shape/layout in editor | Partial model helper; no complete shared edit variant/control found | Blocked | Transactional editor API before AI tool; retain recorded intervals |
| Cursor position/appearance/click rings | Recording interactions + renderer | Passive | Cursor size/order and click-only handling evidence; no arbitrary cursor asset editing API established |
| Auto-Zoom during recorded edits | Recorded source mapping + generated plan | Passive | Timing/zoom model and composition tests |
| Add/move/shorten/remove manual zoom | No complete operation/control found | Blocked | Shared manual zoom editing + persistence + history + export first |
| Recorded drawings | Annotation sidecar/document + clip transforms | Passive | Drawing raster and transformed-cut export tests |
| Edit drawings in editor | No complete AI-compatible transactional sidecar editing path found | Blocked | Typed stroke edits, clock/ownership, staged sidecar versions |
| Clip transitions | Explicit native rejection | Blocked/outside initial scope | Do not expose `SetTransition` just because enum variant exists |

## Navigation/history/output controls that are not AI mutation tools

- Play/Pause, seek, jump back/forward, fullscreen preview, timeline zoom and expansion: UI-only playback/view state. The assistant can explain them, not change unrelated controls while editing.
- Tool tabs, panel open/close, project dropdown: navigation, not video changes.
- Rename project: user-only initially; native metadata coordinator must still revision-bind relevant changes.
- Undo/Redo/history restore: user-controlled; AI batch creates one history entry, but the model cannot execute Undo or approve itself.
- Export quality/destination/start/cancel: user-controlled existing export flow.
- Delete saved recording/project: excluded destructive filesystem action.
- Recorder/camera capture settings, system-tray visibility, notes/teleprompter, development controls, credentials: excluded from editor AI permissions.

## Required registry completion rules

1. Runtime registry is a narrow allowlist, not a reflection of all Tauri commands or `EditOperation` variants.
2. Every candidate needs Phase 1 batch/revision integration and Phase 2 schema/permission tests.
3. Rendering evidence must include native preview as well as export before production certification.
4. Missing/blocked/native-only entries cannot be presented as already available editor AI functionality.
5. Regenerate this inventory from registry definitions in Phase 2 and test that all 13 enhancements occur exactly once.
