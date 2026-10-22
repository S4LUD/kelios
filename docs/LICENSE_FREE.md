# License-free Kelios

All application features are available without activation, a subscription or an account.
This includes all export quality presets, Smart Zoom, camera styling, captions,
voice generation and cloning, audio export, creator tools and AI editing.
Exports have no mandatory Kelios watermark and retain the selected effects.

Optional models still require downloads and sufficient hardware. External AI
providers still require the user's own provider credentials and may charge for usage.
Third-party software and model license notices remain required and are preserved.

The native application no longer polls licensing services or stores new license
receipts. Existing obsolete licensing credentials are not read. Feedback has its
own protected installation identity and keeps the same signed request protocol.
The identity is created only when feedback is sent.

Migration `20261022054835_remove_licensing.sql` removes the licensing schema,
three public licensing RPCs and only the licensing signing secret. The two
licensing Edge Functions are retired; `kelios-feedback`, its data/secret and Auth
are preserved. Historical migrations remain for deployment history, followed by
the retirement migration on a fresh database.

Old application builds still expecting licensing endpoints must be replaced with
this build. Removed license records are recoverable only from a pre-existing backup.

Checks: UI/native Cargo checks, the offline regression suite, Supabase feedback
and retirement tests, and encoder pixel tests for watermark-free output.
