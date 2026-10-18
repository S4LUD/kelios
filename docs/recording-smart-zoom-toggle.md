# Recording-time Smart Zoom toggle

The floating recording toolbar has a Smart Zoom button. Its highlighted and
pressed state reflects the native recorder, not a separately saved preference.
It starts from the recorder's Smart Zoom preference; changing it affects only
the current recording. Paused recordings can be toggled at the paused media time.

Smart Zoom remains non-destructive: the switch controls the generated editor
zoom plan, not the pixels captured into the original recording. Turning it off
does not pause capture or change microphone, camera, manual live zoom, or saved
defaults. Existing export entitlement checks are unchanged.

## Persistence and editing

- Timestamped `smart_zoom_enabled` / `smart_zoom_disabled` interaction events
  preserve each enabled section, including recordings started with Smart Zoom off.
- Automatic lead-in, drag tracking, hold, and exit are generated independently
  inside enabled sections. Off sections cannot inherit motion from nearby activity.
- Exit motion finishes within the enabled section rather than jumping or spilling
  into the disabled section.
- Source interaction events remain immutable. Trimming and reordering inherit the
  switch state at the source range's beginning; speed changes retime the events
  and motion together. Preview and export consume the shared resulting plan.
- Algorithm version 7 retains the existing migration path for older plans.
- The normal interaction sampler reserves 1,000 entries inside the manifest's
  million-event limit for controls. Reaching the limit fails visibly, without
  falsely changing the button state or writing an invalid manifest.

## Verification

Offline tests cover enabled/off windows, repeated and same-time toggles, short
sections, pause-aware timestamps, trimming, speed changes, manifest reloads,
older plan migrations, IPC wiring, acknowledgement, and toolbar size agreement.

Desktop checks still required (not performed by automated tests): record while
toggling on/off, repeat while paused, reload and export the saved project, and
check the added button's layout and drag/menu placement on multiple DPI settings.
