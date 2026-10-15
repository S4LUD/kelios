# Free export branding

`start_editor_export` keeps its existing arguments (`quality`, optional
`freeCompatible`). No caller-provided watermark or plan flag is accepted.
Native verified feature access selects FreeStandard for Standard requests
without High export access. Authorization is checked again after the save dialog;
the reserved worker uses that final snapshot for the entire render.

FreeStandard burns the embedded Kelios mark into every output frame, after
captions, effects, canvas padding and final resolution capping. It cannot use
the source-video stream-copy optimization. Standard/High/Original Pro exports
have no watermark. Free-compatible export does not remove branding.

Preview and encoder share fixed-color SVG artwork and proportional placement:
bottom-right; square artwork 8% of the final canvas short edge; inset 2%.
The thin dark outline maintains contrast over light content. The preview follows
current display entitlements; the export dialog discloses branding explicitly.
The mark is not a selectable timeline element and is never saved into a project
or original recording. Old exports are not changed.

Verification includes decoded-frame checks for Free vs Pro, first/last frames,
landscape/portrait/square canvas, and unchanged source/project bytes. Desktop
preview alignment still requires installed-app visual QA.
