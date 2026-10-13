# Kelios — Supabase licensing production plan

Created: 2026-10-12 (Asia/Manila)

Status: **Customer and administrator APIs deployed; local admin UI, Windows licensing service and owner-approved Free/Pro native gates implemented. Explicit Pro grants are deployed for existing valid keys. Installed-app user tests and operational public-release gates remain open. No automatic billing is implemented.**

Docker is not required or used. Embedded Postgres tests qualify SQL and permission boundaries; authorized live tests qualify the deployed Supabase runtime separately. Explicit Pro entitlement grants are deployed; updated desktop source enforces the approved split. Installation and public rollout remain separate gates. No automatic billing is implemented.

This document is the implementation checklist. Check an item only when its acceptance criteria have evidence. User tests and production deployment gates stay unchecked until completed. Proposed commercial policies below require owner approval; they are not existing app behavior.

The approved Free / Pro matrix, implementation and current automated evidence are tracked in [LICENSING_FEATURE_ENFORCEMENT_PLAN.md](LICENSING_FEATURE_ENFORCEMENT_PLAN.md). This document continues to track license-management infrastructure and operational release requirements.

## 1. Outcome and scope

Let the owner issue licenses, see expiry and activation information, renew or revoke access, and manage device slots. Let customers activate Kelios with a key and understand their license status without technical setup.

Initial scope: Windows desktop, Monthly/Yearly term licenses, private supporter Lifetime licenses, device activation, secure offline receipts, and owner administration. Start with manual issuance; checkout automation requires separate decisions. No separate custom server is required initially: Supabase Edge Functions form the backend.

Not included initially: automated checkout/subscription billing, payment webhooks, customer accounts, a public license marketplace, uploading recordings, or changing AI-provider credentials. Monthly/Yearly licensing is in scope; automatic recurring charging is not approved yet. A license does not pay for third-party AI usage; BYOK remains separate.

Desktop enforcement discourages casual sharing. It cannot make a locally running application impossible to modify, crack, or replay offline.

## 2. Recommended architecture

```text
Kelios settings UI
    → Rust licensing service / native feature checks
    → HTTPS Supabase Edge Functions
    → private Postgres license tables and transactional database functions

Owner → email/password Auth session + database admin grant → private admin functions

Backend signing private key → signed, device-bound license receipt
Kelios embedded public keys → offline signature verification
Windows Credential Manager / protected local storage → device private key and receipt
```

The UI displays native status, not a writable `is_pro` preference. Backend state is authoritative for issuance, renewals, revocation, expiry, and device limits. Rust validates receipts and protects the actual commands, not just buttons.

Supabase supports server-side Edge Function logic and private backend credentials. Publishable keys are public configuration, not permission to administer licenses. Secret/service-role keys bypass RLS and must remain on the backend. [Database security](https://supabase.com/docs/guides/database/secure-data), [API keys](https://supabase.com/docs/guides/getting-started/api-keys).

## 3. Product decisions to approve before enforcement

Confirmed owner decisions (2026-10-12):

- Key-only activation, two active installations per license, and a 72-hour offline receipt refreshed after 24 hours.
- Expiry/revocation must not interrupt an active recording or export.
- Support Monthly, Yearly, and Lifetime licenses.
- Only Monthly and Yearly are public offers. Lifetime is a private supporter arrangement for people who email the owner; do not display a Lifetime pricing card, purchase button, checkout choice, or promotional offer publicly.
- The owner requested email/password-only local administration, without required MFA (2026-10-12). Backend session validation and an explicit administrator allowlist remain mandatory.
- Owner duration request (2026-10-13): local issuance accepts a number of Days, Months, or Years instead of a date picker. Lifetime has no duration. Day-based grants are an owner-issued option, not a new public pricing offer.

Lifetime issuance must require an authorized administrator. Hiding an option in the UI is not authorization: public activation/checkout requests cannot choose a lifetime grant, arbitrary expiry, or additional entitlements. A recipient may see their own license identified as Lifetime in Settings after activation; this is license status, not a public sales offer. Prices, the contact address, supporter eligibility/payment process, and lifetime update/major-version rights are still undecided.

Other defaults below remain proposals unless explicitly confirmed above:

| Decision | Proposed default | Release gate |
|---|---|---|
| Customer identity | Key-only activation; no mandatory account | Approve key-transfer and support/recovery policy |
| Plans/features | Monthly/Yearly public; Lifetime private by owner email arrangement; recovered Free/Pro proposal saved in [the feature enforcement plan](LICENSING_FEATURE_ENFORCEMENT_PLAN.md) | Confirm implementation policy and remaining feature boundaries before enforcement; prices remain undecided |
| Device seats | Two active installations per license (approved) | Approve replacement and key-transfer policy |
| First activation | Internet required | Approve onboarding copy |
| Offline lease | Up to 72 hours; refresh after 24 hours (approved), with jitter | Qualify offline expiry/revocation behavior |
| Term license | Owner-issued days/months/years; authoritative UTC expiry from database issuance time | UTC days are 24 hours; calendar months/years clamp invalid end-of-month dates. Extensions start from the later of existing expiry or database time. Cancellation/payment policy remains undecided |
| Lifetime license | Private supporter offer, issued by authorized admin after email arrangement; no commercial expiry | Decide price/eligibility and included updates/major versions; keep periodic receipt verification |
| Expiry/revocation | Finish already-started recording/export safely (approved) | Approve handling of subsequent premium actions |
| Existing projects | Always allow access, recovery, and non-destructive saving | Approve remaining edit/export gates explicitly |
| Payments | Manual issuance first | Payment automation is a separate later project |
| Region/privacy | Owner-selected Supabase region | Approve jurisdiction, retention, and privacy notice |

Never start gating the app with these assumptions silently. Do not delete projects, interrupt recording finalization, discard an export in progress, or embed licenses into project manifests. Gate decisions are taken at action start; safe completion remains permitted afterward.

### Deferred: customer account-bound licensing

Saved 2026-10-13 (Asia/Manila). The owner explicitly deferred implementation. Key-only activation remains the current policy; this section is a future proposal, not authorization to change the backend, require customer accounts, or revoke existing licenses now.

Optional-email follow-up (2026-10-13): the owner requested an optional email field without adding login yet. Activation now accepts an optional unverified contact email, stored privately on that installation's activation and cached in Windows Credential Manager. The email is proof-bound when supplied, excluded from signed entitlement claims, and never used for authorization, exclusive ownership, automatic migration, or revocation. Blank/omitted email preserves key-only activation. Existing license keys, seats, expiry, and receipts remain valid under their existing rules. Google/email-password login and verified account binding are still deferred.

- [x] Add optional activation email and a reminder that omitting it does not revoke the key; future linking requires verification.
- [x] Qualify optional/legacy activation, malformed email, signed-payload tampering, per-device privacy, and unchanged entitlement claims in the backend suite; deploy the additive migration and customer endpoint version 3.
- [ ] User-qualify the installed email input and future account-linking flow; no verified account-binding claim is made by this update.

Proposed customer flow:

1. The owner assigns a license to a recipient email in local-admin. The existing `customer_ref` is only a display label, not proof of ownership.
2. The customer creates their own email/password account and verifies their email. Supabase Auth manages passwords; administrators do not choose or view them.
3. Redemption requires a backend-verified signed-in account whose verified email matches the assigned recipient. Bind the license transactionally to that account's stable Auth user ID, not permanently to the email string.
4. Subsequent online activation and refresh verify account ownership as well as installation proof. Preserve the two-device limit and device-bound offline receipts; account changes/sign-out must not reuse another account's receipt.
5. A verified email change keeps the license on the same account. Ownership transfers require an explicit authorized procedure, not editing the customer label.

Recovery proposal: password reset by email first; optional customer MFA later. Single-use backup codes are for recovering second-factor access, not replacing a forgotten password or granting a license. Supabase currently documents its recovery-code API as experimental; qualify SDK and deployed-server support before choosing it for production. This does not reinstate required MFA for local-admin. [Email/password authentication](https://supabase.com/docs/guides/auth/passwords), [MFA recovery codes](https://supabase.com/docs/reference/javascript/auth-mfa-recovery-codes-verify).

Existing key-only licenses: the owner noted that old licenses can be revoked when this is implemented later. Decide the exact affected licenses and revoke/reissue them deliberately with replacement account-bound grants; never let possession of an old key alone claim ownership. Revocation is not immediate for already-issued offline receipts (up to 72 hours), and must not interrupt active recordings/exports. No existing license is revoked by saving this plan.

Deferred checklist (leave unchecked until implementation is explicitly requested and verified):

- [ ] Approve customer onboarding, email-change/transfer/recovery policy, and the exact legacy-license transition.
- [ ] Implement verified customer accounts and recipient assignment in local-admin.
- [ ] Enforce transactional account ownership on redemption, activation, refresh, and device management.
- [ ] Preserve account-isolated protected storage, signed offline access, and safe completion of active work.
- [ ] Implement password recovery; separately qualify optional MFA and backup codes if approved.
- [ ] Test wrong-account/email denial, concurrent redemption, email changes, account switching, recovery, and legacy revocation/reissuance before rollout.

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
| `POST /admin/licenses` | Verified Auth JWT, live session, server-side admin role | Create license; show raw key once only |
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

Owner administration uses the separate Next.js project at `local-admin/`, excluded through the root `.gitignore` and not bundled into the desktop app. It includes email/password login, expiry/status/device views, manual issuance, renewal, revocation, and key replacement through authenticated, audited admin functions. MFA is not required, per owner instruction. The backend still validates an active database administrator grant and live Auth session; being local or Git-ignored is not authorization. Browser configuration contains only public project configuration; sessions and newly issued keys are not persisted in browser storage. Start scripts bind to `127.0.0.1:3000`.

Device restoration follow-up (2026-10-13): `restore_device` is deployed in administrator endpoint version 4. It requires an authorized live administrator session and a revoked device on an active, unexpired license. It changes that installation to `deactivated`, not `active`: the application must activate again with its key and installation proof, and normal seat limits still apply. It does not restore the parent license, revive cached receipts, alter expiry/entitlements, or clear contact metadata. Restores are audited and idempotent; replaying a successful restore after a later device revocation cannot undo that revocation. Local-admin has a confirmation and action-specific loading indicator. No live customer license/device was restored during implementation.

- [x] Implement and deploy owner-authorized device restore with license/expiry guards, consistent license-before-device locking, audit attribution, and operation-bound retry safety.
- [x] Backend regression suite qualifies restoration, fresh activation, full seats, expired/revoked licenses, unauthorized/expired sessions, and retries; local-admin passes lint, TypeScript, and existing unit tests.
- [ ] User-qualify the signed-in Restore confirmation and reactivation on the actual installation.

Owner setup: the user-created Auth account for the specified owner email was confirmed, and administrator/Lifetime-issuance permission was granted to that exact account after verification. The agent did not create a password or account. The ignored `local-admin/bootstrap-owner.sql` remains a guarded recovery/setup helper, not a publicly callable bootstrap endpoint. Live sign-in and owner UI qualification remain user tests. The deployed administrator contract is `docs/licensing-admin.openapi.yaml`; its versioned operation endpoint implements the logical admin operations listed above.

## 8. Implementation phases and checklist

### Phase 0 — Decisions and contract

- [x] Owner approved key-only activation, two installations, 72-hour offline receipts refreshed after 24 hours, and uninterrupted completion of active recordings/exports (2026-10-12 conversation).
- [x] Owner selected Monthly/Yearly public offers and Lifetime as a private supporter arrangement via email only (2026-10-12 conversation).
- [ ] Approve section 3 policies, feature gates, ownership/recovery, and region.
- [x] Capture customer API schemas, errors, challenge/signature format, and idempotency rules in `docs/licensing.openapi.yaml`; contract validation passes.
- [x] Add the versioned administrator contract, operation field sets, pagination, errors, authentication, and one-time-key retry semantics.
- [x] Document threat model and remaining protections in section 10.
- [ ] Agree operational budget, rate limits, retention, offline window, and staging/production separation.

Acceptance: approved feature policies and contracts exist. Pricing and operational public-release policies are separate outstanding decisions.

### Phase 1 — Database and isolation

- [x] Deploy versioned foundation migration, constraints, indexes, default-deny RLS/grants, and restricted transactional customer functions.
- [ ] Document and qualify a safe migration rollback/recovery procedure.
- [x] Embedded Postgres tests reject anonymous/authenticated access to licensing tables and privileged RPCs.
- [x] Live concurrent allocation: three simultaneous device requests produce two successes and one `device_limit_reached`; database confirms exactly two active seats.
- [x] Embedded Postgres administrator tests: non-owner and invalid-session denial, password-session owner access, Lifetime permission, retries, renewal, rotation, and revocation.
- [ ] Qualify live owner login and mutations after owner account onboarding.
- [x] Verify the user-created owner account is email-confirmed and grant its exact Auth user ID active administrator/Lifetime-issuance permission.
- [x] Create redacted customer audit events and a private expiry/status/active-seat support view.

Acceptance: unauthorized clients cannot discover or mutate licenses; simultaneous activation cannot oversubscribe seats.

### Phase 2 — Backend issuance and validation

- [x] Implement and deploy customer activation, challenge, refresh, and deactivation against the contract.
- [x] Implement and deploy administrator issuance, renewal, revocation, installation revocation, and license-key rotation.
- [x] Implement atomic customer rate limits, request deduplication, and backend-only signing secret management in Vault.
- [x] Implement password-session administrator authorization with private database allowlist checks, per-owner rate limits, audit actor attribution, and retry-safe mutations. Required MFA removed at owner request.
- [x] Implement dedicated Ed25519 receipt signing; verification exposes only the public key. Local signature and device-binding tests pass.
- [ ] Qualify public-signing-key rotation fixtures and retirement procedure.
- [x] Local and live tests: expired/revoked/Lifetime grants, invalid payload proofs, expired challenges, retries, cross-device rejection, deactivation, and freed-seat reuse.
- [x] Local tests: malformed/oversized inputs, secret-safe dependency failures, and atomic rate-limit rejection.
- [ ] Qualify cross-license isolation, live rate-limit responses, and administrator failure paths.

Acceptance: contract tests pass; no raw key/private credential is exposed in responses beyond intentional one-time issuance or appears in logs.

### Phase 3 — Native service and offline verification

- [x] Implement typed native state, pinned Ed25519 verification, installation binding, dedicated Windows Credential Manager storage, and serialized background refresh.
- [x] Native unit tests: invalid signatures/claims, unknown signing keys, bounded leases, identity consistency, basic clock rollback, and isolated Credential Manager replacement.
- [x] Live native client test: activation, refresh, restart with local verification, copied receipt rejection on another installation identity, and deactivation persisted across restart.
- [ ] Qualify installed-app sleep/resume, disconnected-network expiry/recovery, and full clock rollback across real restarts.
- [ ] Add fault-injection coverage for cancellation, request timeout, stale replies, and corrupt cache; atomic Credential Manager roundtrip already passes.

Acceptance: only valid receipts grant defined entitlements; failures do not corrupt projects or hang the application.

### Phase 4 — UI and native action gates

- [x] Implement Settings key activation, plan/status/local expiry, offline deadline, check-now, and confirmed device deactivation with inline customer-friendly errors. WASM compilation passes.
- [x] Implement the ignored local admin UI, public configuration, loopback-only start scripts, serialized actions, and issuance retry protection; lint, TypeScript, and production build pass.
- [x] Fix duplicate browser Auth clients: window-scoped singleton survives repeated initialization and hot reload; SSR clients remain request-isolated and sessions stay memory-only. Five local regression tests pass (2026-10-13).
- [x] Replace local admin issuance/extension date pickers with positive whole-number durations; add day-based terms. Calendar calculation and retry safety are database-enforced; legacy explicit-date requests and existing grants remain compatible.
- [ ] User-qualify the actual installed Settings and owner administration flows.
- [x] Enforce approved entitlement checks in native actions, including indirect AI-triggered actions where relevant.
- [x] Keep project access/recovery ungated and capture authorization for already-started work. Installed mid-job expiry/revocation tests remain open in Phase 5.
- [x] Add automated policy/state, authorization-cache and export-snapshot tests; empty grants and dev/test frontend flags cannot grant production access. See the enforcement plan for evidence and coverage limits.

Acceptance: UI and native state agree; hiding a disabled button is not the only enforcement.

### Phase 5 — Qualification and owner review

- [x] Automated: backend/RLS and both API contracts pass 8 test groups; native library passes 141 tests with three explicit/manual cases ignored; native licensing live case separately executed and passed.
- [x] Automated: native optimized `custom-protocol` compilation check, WASM UI check, optimized Dioxus web build, and local admin lint/TypeScript/production build pass.
- [ ] Automated: inspect a newly packaged installer for privileged secrets and qualify packaged configuration.
- [ ] Automated: concurrent activation, duplicate/replayed requests, renewal/revocation, backend 429/5xx/timeouts, and receipt/key rotation.
- [ ] Automated: isolated Windows-profile cache/binding tests and no project/media/AI-key leakage.
- [ ] User test: activate on a real Windows installation, restart, disconnect internet, reconnect, deactivate, and replace a device.
- [ ] User test: second-device/seat-limit behavior and admin expiry/renewal screens.
- [ ] User test: expire/revoke during a real recording and export; verify completion, reopening, recovery, and understandable messages.
- [ ] Owner/security review: approved production policies, privacy notice, support recovery, administrator access and backup/restore procedure.

Acceptance: publish recorded results with real pass/fail evidence; never check user tests because compilation passed.

### Phase 6 — Deployment and release

- [x] Owner authorized publishing the Edge Function and testing the linked Supabase project without Docker; dedicated schema and Vault signer deployed.
- [ ] Confirm production/staging designation, domain/region, retention, and operational policies before public rollout.
- [ ] Deploy staging first; qualify authentication modes, rate limits, logs, and key rotation using synthetic licenses.
- [ ] Verify backups and restore drills; configure redacted alerts for activation failures, refresh errors, anomalous attempts, and seat inconsistencies.
- [ ] Package an isolated release with only public configuration; inspect it for privileged secrets.
- [ ] Roll out to a small authorized pilot before public enforcement.
- [ ] Document rollback: a server policy change cannot rescue an already offline client; provide a signed recovery update/receipt path and preserve existing work.
- [ ] Enable enforcement only after all release gates and owner approval are complete.

Acceptance: production configuration, support, operational recovery, and actual installed-release tests are verified. No blanket “production ready” claim based only on unit tests.

## 9. Authorization and next action

The owner authorized backend deployment and synthetic live testing on 2026-10-12, then approved the Free/Pro split and explicit Pro grants for existing valid keys on 2026-10-13. These approved changes are implemented; keys, expiry and seats were preserved. Payment services, pricing, customer account binding and public rollout still require separate decisions.

Maintain this single checklist rather than generating disposable phase reports. Link evidence from completed checks when available. Keep user/deployment tests open until actually performed.

## 10. Threat model and implementation evidence

| Threat | Current protection | Remaining work / residual risk |
|---|---|---|
| Key guessing / sharing | 192-bit random keys; only SHA-256 hashes stored; two transactional device slots | A willingly shared key can activate an available slot; customer recovery policy remains undecided |
| Seat races | License-row lock covers checking and allocating seats; live three-request race passed | Repeat under larger controlled load before public rollout |
| Replay / payload substitution | Two-minute, operation/device/request/payload-bound signed challenges; transactional consumption and digest-bound retries | Rate-limit/abuse monitoring and administrator mutation qualification remain open |
| Copied receipts | Pinned native Ed25519 checks, issuer/audience/version validation, bounded claims, and installation key binding; live copied-receipt test passed | Hostile extraction of both the protected device key and receipt by a compromised OS cannot be fully prevented |
| Clock rollback | Signed UTC deadlines, monotonic elapsed-time checkpoints, rollback detection, and fresh online verification after correcting the clock | Real sleep/resume/restart qualification remains open; hostile OS snapshots cannot be fully prevented |
| Privileged secret exposure | Backend-only service credentials; signer seed in Vault; client tables denied; public key contains no private component; admin kernel checks a live authorized session | Operational key rotation and packaged-app inspection remain open; no mandatory MFA by owner decision |
| Backend outage / denial of service | Bounded HTTP/operation timeouts, limited jittered retries, refresh backoff, and offline validity never extended by failure | Fault-injection and operational anti-abuse qualification remain open; database rate limits alone do not prevent perimeter DoS |
| Lifetime escalation | Customer requests reject plan/expiry/entitlement fields; only a permitted owner can issue Lifetime through the administrator kernel | Live owner UI issuance test remains open |

Evidence recorded 2026-10-12:

- `npm test --prefix supabase`: **6/6 test groups passed**, using embedded Postgres, the actual migrations, and customer handler. Includes a regression for null term expiry and mixed-case UUID requests.
- Live `kelios-license` version 2: public-key response, signed receipt verification, two-seat concurrency, unchanged retry receipt, payload tampering, cross-device refresh, deactivation retry, stale activation rejection, freed-seat reuse, expiry/revocation, expired challenge, and bounded Lifetime lease passed. Short term receipts were capped by commercial expiry; Lifetime lease was exactly 259,200 seconds.
- One synthetic license and its three installation records, associated audit events, challenges, retries, and device rate buckets were deleted after qualification. Database confirmed zero remaining fixture licenses. No customer licenses, recordings, or projects were modified.
- Supabase security advisor reported informational [RLS without policies](https://supabase.com/docs/guides/database/database-linter?lint=0008_rls_enabled_no_policy) notices: intentional default-deny for all nine private backend tables, additionally protected by revoked client grants.
- The missing plan foreign-key index was added in the integrity migration. Remaining performance notices concern [unused indexes](https://supabase.com/docs/guides/database/database-linter?lint=0005_unused_index) on a newly deployed schema; retain them pending representative workload evidence.
- Follow-up implementation: customer/admin contracts and **8/8 backend test groups** pass. Admin endpoint version 2 uses platform JWT verification plus a live database owner-session check. Anonymous admin access is rejected; a native fetch confirmed loopback browser CORS preflight returns 204 with the exact allowed origin.
- Windows native licensing unit tests passed **6/6**; the full native library run passed **141 tests**, with three explicit/manual cases skipped. The synthetic live-client case was separately run and passed activation, signed receipt verification, refresh, restart/offline cache loading, installation binding rejection, detection and online recovery from a clock jump, deactivation, and restart after deactivation. Its temporary remote license and both test installations were removed, and the ignored local key fixture was deleted. No desktop app/dev process was launched.
- Read-only inspection of the deployed administrator kernel confirms no `aal2` requirement and no anonymous RPC execution grant. Owner email/password login is sufficient only with a live session and explicit database owner permission.
- Rotation regression qualified and deployed: releasing installations during key replacement rejects their old refresh proofs and old key, but allows reactivation with the newly issued key. A direct device revocation still blocks reactivation with the current key. This avoids permanently locking a legitimate installation out after key replacement.
- Optimized frontend assets were rebuilt and bundled into `dist/public`; the native optimized compilation check and the generated frontend remain separate from installed-release/user qualification.
- Latest security advisor also reports [leaked-password protection disabled](https://supabase.com/docs/guides/auth/password-security#password-strength-and-leaked-password-protection). Review this Auth setting and its plan availability before public release; it is not MFA and was not silently enabled. Default-deny RLS notices remain informational. The admin bundle contains the SDK's `sb_secret_` prefix validator, but a follow-up scan found zero configured secret-key literals. The admin app is configured with the public publishable key only.
- Duration follow-up (2026-10-13): administrator endpoint version 3 and the duration migration are deployed. Backend suite passes 10/10 groups; local admin passes 7/7 tests, lint, TypeScript, and production build; native receipt suite passes 4/4 tests and WASM checking passes. Live read-only SQL confirms month-end, leap-year, and seven-day arithmetic. No existing license or expiry was changed. Updated Kelios code accepts day-based receipts; older installed builds must be updated before using those keys.
- The local admin project passed lint, TypeScript validation, and its optimized Next.js production build. Its source, public `.env.local`, dependencies, and build output remain Git-ignored.

Recovery procedure to qualify before public rollout: stop new licensing issuance/activation traffic, preserve a verified database/Vault backup and audit history, restore the previously tested Edge bundle only if its schema contract remains compatible, and use a reviewed forward migration for schema corrections. Do not drop the licensing schema or regenerate the signing secret to undo a deployment: existing receipts and customer recovery depend on that key. Destructive teardown is appropriate only for an explicitly disposable test project with owner approval. Backup/restore and signing-key rotation drills are not yet performed.
