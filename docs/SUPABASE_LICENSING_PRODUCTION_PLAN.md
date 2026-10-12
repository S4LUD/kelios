# Kelios — Supabase licensing production plan

Created: 2026-10-12 (Asia/Manila)

Status: **Planning only. No licensing code, database, deployment, billing integration, or enforced feature gates have been implemented.**

This document is the implementation checklist. Check an item only when its acceptance criteria have evidence. User tests and production deployment gates stay unchecked until completed. Proposed commercial policies below require owner approval; they are not existing app behavior.

## 1. Outcome and scope

Let the owner issue licenses, see expiry and activation information, renew or revoke access, and manage device slots. Let customers activate Kelios with a key and understand their license status without technical setup.

Initial scope: Windows desktop, manually issued licenses, expiry/lifetime support, device activation, secure offline receipts, and owner administration. No separate custom server is required initially: Supabase Edge Functions form the backend.

Not included initially: checkout, subscriptions, payment webhooks, customer accounts, a public license marketplace, uploading recordings, or changing AI-provider credentials. A license does not pay for third-party AI usage; BYOK remains separate.

Desktop enforcement discourages casual sharing. It cannot make a locally running application impossible to modify, crack, or replay offline.

## 2. Recommended architecture

```text
Kelios settings UI
    → Rust licensing service / native feature checks
    → HTTPS Supabase Edge Functions
    → private Postgres license tables and transactional database functions

Owner → MFA-authenticated admin functions → same private database

Backend signing private key → signed, device-bound license receipt
Kelios embedded public keys → offline signature verification
Windows Credential Manager / protected local storage → device private key and receipt
```

The UI displays native status, not a writable `is_pro` preference. Backend state is authoritative for issuance, renewals, revocation, expiry, and device limits. Rust validates receipts and protects the actual commands, not just buttons.

Supabase supports server-side Edge Function logic and private backend credentials. Publishable keys are public configuration, not permission to administer licenses. Secret/service-role keys bypass RLS and must remain on the backend. [Database security](https://supabase.com/docs/guides/database/secure-data), [API keys](https://supabase.com/docs/guides/getting-started/api-keys).

## 3. Product decisions to approve before enforcement

Recommended starting policies, not finalized requirements:

| Decision | Proposed default | Release gate |
|---|---|---|
| Customer identity | Key-only activation; no mandatory account | Approve key-transfer and support/recovery policy |
| Plans/features | Explicit versioned entitlement lists | Define exactly which actions require a license |
| Device seats | Two active installations per license | Approve count and replacement policy |
| First activation | Internet required | Approve onboarding copy |
| Offline lease | Up to 72 hours; refresh after 24 hours, with jitter | Approve maximum offline/revocation delay |
| Term license | Fixed UTC expiry | Decide whether duration begins at issuance or first activation |
| Lifetime license | No commercial expiry, but renewable offline receipt | Approve distinction between lifetime ownership and offline lease |
| Expiry/revocation | Finish already-started recording/export safely | Approve handling of subsequent premium actions |
| Existing projects | Always allow access, recovery, and non-destructive saving | Approve remaining edit/export gates explicitly |
| Payments | Manual issuance first | Payment automation is a separate later project |
| Region/privacy | Owner-selected Supabase region | Approve jurisdiction, retention, and privacy notice |

Never start gating the app with these assumptions silently. Do not delete projects, interrupt recording finalization, discard an export in progress, or embed licenses into project manifests. Gate decisions are taken at action start; safe completion remains permitted afterward.

## 4. Data model

Use SQL migrations, UTC `timestamptz`, server-generated timestamps, foreign keys, uniqueness constraints, and explicit checks.

| Table | Essential fields and purpose |
|---|---|
| `license_plans` | ID, version, display name, allowed entitlements, default seat policy; changes must not silently alter previously issued grants |
| `licenses` | UUID, unique key hash, non-secret display suffix, plan/version, entitlements, `expires_at` nullable only for lifetime, status, device limit, entitlement revision, created/updated times, optional customer reference |
| `license_activations` | UUID, license ID, installation public key/fingerprint, user-chosen device label, activation/last-seen times, revoked/deactivated times; unique active device identity per license |
| `license_admins` | Approved Supabase Auth user IDs and narrowly scoped server-managed roles |
| `license_audit_events` | Actor, action, license/activation IDs, before/after metadata, request ID, server timestamp; no raw keys or device secrets |
| `license_request_dedup` | Scoped idempotency key, request digest, outcome reference, expiry; replay protection and retry-safe mutations |

Generate license keys with a cryptographically secure RNG and at least 128 bits of entropy. Normalize only documented separators/case. Store a SHA-256 digest of the high-entropy key, not the recoverable raw key. Display the key once at issuance; lost keys are rotated, not revealed from the database. Key rotation invalidates the old key and is audited.

Use a random installation identity and a per-installation asymmetric key pair. Avoid invasive hardware serial/MAC collection. The device credential proves installation possession, not an unbreakable physical-machine identity. OS/profile reinstalls can require seat replacement.

Protect tables in a private, non-Data-API-exposed schema where practical. Where exposed, enable RLS with default-deny grants. No anonymous/authenticated client may enumerate licenses, read key hashes, change expiry, increase seats, or issue entitlements. Restrict database function execution too; RLS does not replace backend authorization or protect code using privileged credentials.

Activation must atomically lock the license row, check status/expiry, reuse an existing device seat, and allocate a new seat only if capacity remains. Concurrent requests must never exceed the seat count. Do not count-and-insert in separate unprotected requests.

## 5. API contract to implement first

Publish a versioned OpenAPI contract under `docs` before coding the handlers. Proposed routes below are logical operations; finalize their Supabase function paths in the contract. Use native HTTP requests, not arbitrary URLs supplied by the UI.

| Operation | Authorization | Result |
|---|---|---|
| `POST /license/activate` | License key + installation public key + proof of private-key possession | Transactional seat assignment and signed receipt |
| `POST /license/challenge` | Installation/activation reference | Short-lived, single-use random challenge; no license metadata disclosure |
| `POST /license/refresh` | Device-signed server challenge | Current signed receipt or definitive expired/revoked result |
| `POST /license/deactivate` | Device-signed challenge | Release this device's seat; idempotent |
| `POST /admin/licenses` | Verified Auth JWT, server-side admin role, MFA | Create license; show raw key once only |
| `GET /admin/licenses` | Verified admin | Paginated expiry, status, plan, and seat information |
| `POST /admin/licenses/{id}/renew` | Verified admin + idempotency key | Validated new expiry and entitlement revision |
| `POST /admin/licenses/{id}/revoke` | Verified admin + idempotency key | Audit and revoke future refresh/activation |
| `POST /admin/activations/{id}/revoke` | Verified admin + idempotency key | Release/revoke a selected installation |
| `POST /admin/licenses/{id}/rotate-key` | Verified admin + idempotency key | Replace a compromised/lost key; approve whether existing seats remain valid |

Device signatures cover operation, challenge, activation ID, payload hash, and protocol version. Challenges expire and are consumed transactionally; reject replay or cross-operation reuse. The publishable project key is never treated as customer or administrator authentication.

Key-only activation needs explicit custom authorization. Do not assume a publishable key authenticates a customer, or disable JWT verification on admin routes to make them work. Declare and test the appropriate auth mode for each deployed function. [Edge Function authentication](https://supabase.com/docs/guides/functions/auth).

Contract requirements:

- Strict input schemas; bounded key/body sizes, finite numbers, allowlisted plans/entitlements and supported protocol versions.
- Stable error codes: `invalid_license`, `license_expired`, `license_revoked`, `device_limit_reached`, `activation_revoked`, `proof_invalid`, `challenge_expired`, `rate_limited`, `service_unavailable`, and `unsupported_client`.
- Generic activation errors that do not disclose customer identity or enable useful key enumeration. Internal detail goes into redacted logs.
- Rate limits by source and license/device identifiers; retries use bounded exponential backoff and jitter. Return `Retry-After` where appropriate.
- Idempotency keys and request-digest matching for activation and admin mutations. An issuance retry must not create a second license; if the one-time key display is lost, use the documented rotation flow.
- Avoid raw-key logging, URL query keys, redirects carrying credentials, response caching, and storing sensitive requests in diagnostics/CI artifacts.
- Appropriate HTTP statuses, request IDs, `Cache-Control: no-store`, and documented timeout/cancellation behavior.

## 6. Signed receipt and offline policy

Use a dedicated asymmetric signing key, separate from Supabase Auth signing keys. Recommended format: versioned JWS with Ed25519 after verifying support in the chosen Edge runtime and Rust crypto library. Pin the algorithm and use maintained libraries; do not implement cryptography manually or allow tokens to choose arbitrary verification URLs/algorithms.

Receipt claims: issuer, audience `kelios-windows`, format version, signing `kid`, license ID, activation ID, device public-key fingerprint, plan/version, entitlements, entitlement revision, issued-at, refresh-after, offline-valid-until, and commercial expiry when applicable.

Native validation checks signature, trusted issuer/audience, supported version, known `kid`, time ordering, expiry, entitlement schema, and local installation binding. Require possession of the protected installation private key, not merely a matching device ID string. A copied receipt alone must not activate another profile.

For term licenses, `offline_valid_until` cannot exceed commercial expiry. Lifetime licenses still have short-lived receipts, so revocation and seat changes eventually take effect. A network error may retain an already valid receipt but must never create a fresh grace period. A signed explicit revocation invalidates local access at the next successful check.

Record last trusted server time; use monotonic elapsed time while running and detect substantial wall-clock rollback across restarts. Require online verification on suspicious rollback, rather than extending the lease. This mitigates ordinary clock changes, not hostile OS/profile snapshots. Document that offline revocation can take up to the signed lease duration; immediate offline revocation is impossible.

Public verification keys ship with the app; private signing keys stay in backend secrets. Rotation sequence: distribute support for the new public key first, switch issuance later, retain verification of old receipts until their maximum lifetime ends, then retire old keys. Have a separate compromised-key recovery plan for offline/outdated clients.

## 7. Desktop implementation and UX

Add a dedicated Rust licensing module and typed state machine: unactivated, checking, active-online, active-offline, needs-online-check, expired, revoked, device-limit, and service-error. Distinguish a network failure from a definitive invalid license.

Reuse the project's Windows credential-storage approach without reusing AI credential names. Store installation secrets and sensitive license state outside project files, settings JSON, browser localStorage, logs, and exported media. Use atomic writes and a single serialized refresh/activation coordinator. Ignore stale replies after deactivation, key replacement, or profile change.

Refresh asynchronously at startup and before new gated actions when due; never block every frame or continuously call the server. Recheck after resume from sleep. Bounded retries and cancellation must not freeze the recorder, editor, or app shutdown. No fallback that grants paid access simply because a request failed.

Settings section:

- License key input with one Activate button and inline progress/error.
- Plan, status, expiry date in the user's timezone, and active device information.
- Clear lifetime wording; distinguish it from the offline-check deadline.
- Check now and Deactivate this device actions; no technical JWT/token text.
- Helpful device-limit recovery message; no silent eviction of another installation.
- Non-disruptive expiry reminders; no repeated popups during recording.

Owner administration initially uses restricted Supabase dashboard access plus admin-only functions. Provide a read-only expiry/activation view. Issue, renew, revoke, and rotate through audited functions, not routine direct row editing. A dedicated admin web UI is optional after the core system is qualified; it must not embed backend secret keys.

## 8. Implementation phases and checklist

### Phase 0 — Decisions and contract

- [ ] Approve section 3 policies, feature gates, ownership/recovery, and region.
- [ ] Capture typed API schemas, errors, examples, challenge/signature format, and idempotency rules in OpenAPI.
- [ ] Document threat model: key guessing/sharing, seat races, replay, receipt copying, clock rollback, privileged-key exposure, and backend outages.
- [ ] Agree operational budget, rate limits, retention, offline window, and staging/production separation.

Acceptance: approved policies and contract exist; no enforcement is enabled.

### Phase 1 — Database and isolation

- [ ] Implement reversible SQL migrations, constraints, indexes, default-deny access, and restricted transactional functions.
- [ ] Test anonymous/user/admin authorization and device-seat concurrency with a local test database.
- [ ] Create redacted audit events and support queries for expiry, upcoming expirations, and active seats.

Acceptance: unauthorized clients cannot discover or mutate licenses; simultaneous activation cannot oversubscribe seats.

### Phase 2 — Backend issuance and validation

- [ ] Implement issuance, activation, challenge, refresh, deactivation, renewal, revocation, and key rotation against the contract.
- [ ] Add MFA-enforced administrator authorization, rate limiting, request deduplication, and secret management.
- [ ] Implement dedicated receipt signing and public-key rotation fixtures.
- [ ] Test expired/revoked/lifetime keys, invalid proofs, challenge replay, request retries, malformed input, and cross-license/device access.

Acceptance: contract tests pass; no raw key/private credential is exposed in responses beyond intentional one-time issuance or appears in logs.

### Phase 3 — Native service and offline verification

- [ ] Implement typed licensing state, signature validation, installation binding, credential storage, and serialized background refresh.
- [ ] Test expiry boundaries, invalid signature/claims, unknown keys, copied receipts, clock rollback, sleep/resume, and offline recovery.
- [ ] Verify cancellation, timeout, stale replies, corrupted cache, and atomic persistence.

Acceptance: only valid receipts grant defined entitlements; failures do not corrupt projects or hang the application.

### Phase 4 — UI and native action gates

- [ ] Implement Settings activation/status/expiry/device controls and customer-friendly messages.
- [ ] Enforce approved entitlement checks in native actions, including indirect AI-triggered actions where relevant.
- [ ] Preserve project access/recovery and safe completion of already-started jobs across expiry/revocation.
- [ ] Add automated state/action tests; confirm dev/test overrides cannot grant production access.

Acceptance: UI and native state agree; hiding a disabled button is not the only enforcement.

### Phase 5 — Qualification and owner review

- [ ] Automated: database/RLS tests, API contract tests, Rust tests, WASM/release compilation, secret scanning, and packaged-config checks.
- [ ] Automated: concurrent activation, duplicate/replayed requests, renewal/revocation, backend 429/5xx/timeouts, and receipt/key rotation.
- [ ] Automated: isolated Windows-profile cache/binding tests and no project/media/AI-key leakage.
- [ ] User test: activate on a real Windows installation, restart, disconnect internet, reconnect, deactivate, and replace a device.
- [ ] User test: second-device/seat-limit behavior and admin expiry/renewal screens.
- [ ] User test: expire/revoke during a real recording and export; verify completion, reopening, recovery, and understandable messages.
- [ ] Owner/security review: approved production policies, privacy notice, support recovery, administrator access and backup/restore procedure.

Acceptance: publish recorded results with real pass/fail evidence; never check user tests because compilation passed.

### Phase 6 — Deployment and release

- [ ] Explicitly authorize Supabase provisioning, production migrations, secrets, domain/region, and deployment.
- [ ] Deploy staging first; qualify authentication modes, rate limits, logs, and key rotation using synthetic licenses.
- [ ] Verify backups and restore drills; configure redacted alerts for activation failures, refresh errors, anomalous attempts, and seat inconsistencies.
- [ ] Package an isolated release with only public configuration; inspect it for privileged secrets.
- [ ] Roll out to a small authorized pilot before public enforcement.
- [ ] Document rollback: a server policy change cannot rescue an already offline client; provide a signed recovery update/receipt path and preserve existing work.
- [ ] Enable enforcement only after all release gates and owner approval are complete.

Acceptance: production configuration, support, operational recovery, and actual installed-release tests are verified. No blanket “production ready” claim based only on unit tests.

## 9. Authorization and next action

This plan authorizes no deployment or commercial decision. Implementation can begin with the contract and local database fixtures after the owner confirms section 3. Provisioning Supabase, generating real keys, changing production licenses, adding payment services, and deploying enforced licensing require explicit authorization.

Maintain this single checklist rather than generating disposable phase reports. Link evidence from completed checks when available. Keep user/deployment tests open until actually performed.
