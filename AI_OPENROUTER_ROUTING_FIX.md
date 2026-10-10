# OpenRouter routing compatibility fix

October 9, 2026. Source changes implemented; compilation/runtime verification
not run, following the user's instruction not to run builds.

- Strict remains the default, including migration of existing model-only
  preferences. It enforces ZDR/no data collection; no automatic downgrade.
- Standard routing is explicitly selectable in Connection setup. Saving it
  requires acknowledgment of provider/account processing and retention policy,
  enforced natively as well as in the UI. Standard does not promise ZDR or
  no training/retention and does not override account restrictions.
- The saved mode flows into BOTH the connection probe and editing requests.
  Mode changes invalidate qualification, active requests and pending proposals.
  Tool parameter requirements, credential security, validators and explicit
  Apply remain unchanged. No model fallback, plugin or arbitrary endpoint added.
- Generic HTTP 404 now reports route unavailability. Only bounded provider
  error data that identifies a data/privacy-policy restriction receives the
  privacy category. GET endpoint errors are not mislabeled as inference privacy
  failures. Raw provider messages/metadata never reach UI/diagnostics.
- Optional reasoning is disabled during the synthetic connection probe where
  model metadata advertises support. Mandatory reasoning is not disabled and
  uses the bounded larger completion ceiling. Editing reserves a 1,024-token
  reasoning budget only when model metadata advertises token-budget support
  and the completion ceiling leaves sufficient room. Truncation is distinct
  from refusal, with no automatic billable retry.
- Regression cases added for strict-default migration, unknown modes, routing
  payloads, safe error classification, optional probe reasoning and truncation.
  They have NOT been executed for this change. Syntax formatting and Git
  whitespace checks passed; these are not compilation or runtime evidence.

After your own rebuild: Connection → Routing privacy → Standard → acknowledge
provider processing/retention → Save connection → approve Test connection.
Use the same exact model ID; do not supply the key in chat. If account settings,
availability or required parameters still exclude the route, the app will
report that instead of changing models or relaxing restrictions silently.

The earlier Phase 4 installer predates this fix. Existing phase acceptance does
not certify this change. Recheck connection, mode persistence, request payloads,
credential replacement/removal, cancellation and proposal invalidation before
calling the updated release production-verified.
