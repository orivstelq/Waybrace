# Shared tenant budgets and usage exports

A team can share one daily limit across several gateway keys while keeping
separate key limits and model permissions. The tenant name identifies a
budget pool. It grants no model access and creates no separate administrator
or storage boundary. Only trusted host operators should have ledger access.

## Enroll keys

Stop Waybrace, [back up the database](recovery.md), and save the matching
configuration. List the existing keys and inspect every page. Edit the same
configuration used for the database.

```sh
waybrace keys --config gateway.toml list --limit 100 --output json
```

Add tables like these, using persistent key IDs from the registry. The
example allocates USD 2 per UTC day to support and USD 5 to search.
One million microdollars equal one US dollar.

```toml
[ledger.tenants.support]
keys = ["helpdesk", "triage"]
limit_micro = 2000000
concurrency = 4

[ledger.tenants.search]
keys = ["indexer"]
limit_micro = 5000000
```

List every active key exactly once. Future key IDs can be listed before
creation. Tenant names and key IDs are case-sensitive and accept 1 to 64
ASCII letters, digits or `_.:-`. Use at most 64 nonempty pools and 1,024
listed IDs in total. Every limit is a nonnegative integer. Omit the tables
on a new ledger to use instance and per-key limits alone.

```sh
waybrace check-config --config gateway.toml
waybrace serve --config gateway.toml
```

Static validation checks the document only. The first writable open,
including a key-management command or server startup, applies migration 3
and checks stored membership under the owner lock. Enrollment commits
before serving, even if a later startup step fails. Missing active keys or
a changed assignment reject the entire enrollment. Creating or importing
an unlisted key fails in the transaction that would have added it.

**A binding is permanent for the lifetime of this ledger.** Once a key has
been enrolled, restoring a configuration without tenant budgets fails.
Revocation does not erase the binding. Revoked IDs may be omitted from
the file. To rotate credentials, add a fresh ID in the same pool and
revoke the old ID. To correct an accidental assignment, revoke the key
and create a replacement in the intended pool. Past exposure stays with
the original pool. A previously unbound revoked key may be listed to
include its historical charges. Keep limits and membership changes offline
and restart the gateway.

Migration 3 adds tables without rewriting previous attempts. Older versions
cannot safely enforce the new budgets. For a binary downgrade before any
new activity, restore the matching pre-upgrade backup and configuration
into a separate private directory. Once new attempts or key changes exist,
preserve the upgraded ledger and resolve differences before any restore.
Never delete migration records or edit bindings to force a downgrade.

## Limit concurrent work

Optionally set `concurrency` per pool from 1 through
`gateway.limits.requests`. Omit it for the original global and per-key
behavior. Choose a limit below shared request and target caps to leave
headroom for other pools. A tenant slot covers model discovery or one
logical chat through downstream teardown, including retries and streams.
A full pool returns 429 `tenant_capacity_exhausted` without charging a rate
token, reserving budget or waiting. Target limits still apply per attempt.
Only authenticated key assignments determine membership. Restart to change
capacity. No scheduling fairness or dedicated provider slots are guaranteed.

## Inspect consumption

Stop the gateway before running ledger commands. A read-only command
cannot migrate an old database or enroll existing keys.

```sh
waybrace ledger --config gateway.toml summary --output json
waybrace ledger --config gateway.toml summary --tenant support --output json
waybrace ledger --config gateway.toml summary --key helpdesk --output json
waybrace ledger --config gateway.toml unresolved --output json
```

Each attempt must fit all applicable limits in one SQLite write transaction.
Each scope counts settled and reconciled charges from the admission day
plus all outstanding reservations and unresolved liabilities, including
those from earlier days. A newly enrolled key brings its existing exposure
with it. The clock cannot move the window behind the last committed
admission. A reservation equal to the remaining balance fits. A zero
balance admits only zero-cost estimates. The summary reports `exhausted`
when exposure exceeds the limit, for example after above-estimate usage.

An insufficient balance returns HTTP 403 with `budget_exceeded`. Estimates
use configured prices, serialized request size and the output allowance.
Actual charges can exceed an estimate. Reconcile unknown usage only after
reviewing provider evidence. Reconciliation retains the admission day.
The ledger cannot establish an exact provider invoice.

## Export a page of usage

```sh
umask 077
waybrace ledger --config gateway.toml usage --limit 100 --output json > usage-1.json
```

The JSON array includes all attempt states in ascending attempt ID order.
Pass the last row's `id` to `--after` for the next page. The cursor is
exclusive. The default page holds 50 rows and the maximum is 200. Stop
on an empty page. Keep the gateway stopped and avoid other writers for
the whole export. IDs do not encode chronological order across restarts.
Start from the beginning for a new report.

- `request_id` and `ordinal` group attempts for one request. Timestamps
  are Unix seconds. `day_utc` counts UTC days since the Unix epoch.
- `tenant_id` and `tenant_bound_at` identify the persistent assignment.
  A null `tenant_limit_micro` means no pool applied at admission, including
  attempts before enrollment. Limits and `rates` reflect admission time.
- `charge_micro` holds the settled or reconciled total. Null means no
  final charge has been recorded. Never add `reserved_micro` to a final
  charge. Released reservations contribute no spend.
- `evidence_kind` distinguishes estimates, missing evidence, partial
  counters and reported usage. `evidence` preserves available provider
  counters. `reconciliation_reason` records a manual adjustment reason.

Exports omit credentials, digests, prompts and completions. Protect these
files because they identify keys, tenant names, models, prices and usage.

## Duplicate submissions and financial exposure

[Guarded chat](reference.md#duplicate-dispatch-guard) claims an identifier
in the same transaction as the first reservation. A 409 creates no new
attempt or journal entry. An earlier uncertain attempt still counts against
all applicable budgets even if a fallback later settles. Closing the last
liability starts the 24-hour reuse window. Revocation and guard expiry
never refund a charge or resolve a liability.
