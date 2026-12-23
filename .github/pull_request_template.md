<!-- Replace the illustrative compute example with your own evidence. Redact secrets. -->

## Context

<!-- Who is affected and why now? Bob knows a compute name hidden from his picker. -->

## Behavior changes

<!-- Link the contracts and compare before and after, or state runtime behavior is unchanged.
A direct query previously reached the engine. Now Bob gets 403 and Alice still succeeds.
See crates/server/features/journey-compute.feature. -->

## What changed

<!-- Describe the diff and scope. The server checks the grant before dispatch and audits refusals. -->

## Tests and evidence

<!-- Give commands, results and limits. Include RED, GREEN, owner tests, handoffs and skips.
just bdd showed an unexpected engine call, then zero calls and a refused audit event.
The stub engine leaves live SQL permissions unverified. -->

## Risks and rollback

<!-- Name warning signs, recovery and persistent effects. If granted users see 403,
restore a known safe build and recheck both grants. Existing audit events remain. -->

## Next steps

<!-- Separate prerequisites from follow-ups and link dependencies, or say none.
Verify the permitted path before merge. Follow up with a live audit check. -->
