# Changelog

## v1.1.0 (unreleased)

- Claim optional [Idempotency-Key](docs/reference.md#duplicate-dispatch-guard)
  identifiers transactionally by gateway key. Return 409 on reuse within
  retention. Migration 4 requires a [backup](docs/recovery.md) first.
- Add optional shared [tenant concurrency](docs/budgets.md#limit-concurrent-work)
  and a distinct 429 response. Preserve existing limits when omitted.
- Coordinate SQLite writers within existing deadlines. Keep separate
  reservation and dispatch commits and the previous commercial retry policy.
- Report admission denials in metrics, the local console and terminal.
  Extend the loopback lab, recorded demo and upgrade checks.

## v1.0.0

- Added a read-only local [operator console](docs/operations.md#browser-console)
  and a static demo with four recorded mock scenarios. New request records
  include duration and the position of response commitment.
- Replaced the previous mark with [outlined Waybrace artwork](docs/branding.md),
  transparent PNG exports and browser icons. Native archives include the artwork.
- Retained indexed instance and key budget sums and added a tenant scope.
  Release the ledger lock explicitly after a successful pool drain.

- Added stable weighted primary selection, explicit fallback-only targets,
  alias deadlines and request cost ceilings. Added `simulate`, `diff-config`
  and validated model policy reload on SIGHUP. See [policy](docs/policy.md).
- Added [tenant pools and paginated usage exports](docs/budgets.md).
  Migration 3 applies on writable open. Back up first. Once enrolled, keys
  cannot move between pools. Removing their configuration cannot undo enrollment.
- Changed the retry contract. Public HTTPS and local Ollama stop on ambiguous
  dispatch failures including HTTP 429 and 5xx. Remove external automatic
  retries before using billable routes. Synthetic mocks keep fault retries.
- Rejected shared commercial provider credentials and positional chat
  arrays. Kept ambiguous usage out of settlement. Updated Serde and serde_json.
- New traces use algorithm 2 with deterministic retry jitter and dispatch
  safety checks. Replay still reads algorithm 1. Older binaries cannot read
  the new traces.
- Packaged the loopback demo, component inventory, revision manifest and
  individual archive checksums. See [installation](docs/install.md).

## v0.1.0

- Added opt-in official HTTPS transport with connection-time DNS filtering,
  Rustls verification, and distinct public and mock credential policies.
- Added explicit local Ollama mode and a trusted-proxy policy for private
  interfaces.
- Added release packaging, pinned container builds, historical migration
  checks, synthetic stress and benchmark procedures, and operator guidance.

- Added structured diagnostics, bounded Prometheus metrics, and optional
  loopback OTLP HTTP trace export.
- Added an authenticated read-only operational listener, retained routing
  records, and the `inspect`, `replay`, and `top` commands.
- Added seeded local provider faults and verification for replay, operational
  isolation, and terminal navigation.

- Added SQLite-backed per-instance and per-key budget admission, per-attempt
  reservations, durable dispatch markers, settlement, and restart recovery.
- Added persistent gateway key issuance, digest import, listing and revocation,
  plus offline ledger summaries and audited liability reconciliation.
- Preserved native provider usage evidence, including cache categories, and
  required a durable financial outcome before normal stream termination.

- Added local Anthropic Messages and Ollama Chat adapters with normalized
  text, streamed terminal states, and provider-specific usage evidence.
- Added deterministic ordered fallback, bounded retries, per-key admission
  limits, target capacity, and generation-aware circuit breakers.

- Added `serve` with authenticated local model discovery and OpenAI-compatible
  text chat through an explicitly configured loopback mock.
- Added bounded HTTP transport, SSE normalization and commitment, request
  cancellation, graceful shutdown, and real-socket coverage.
- Established the Waybrace engineering contract and V1 specification.
- Added an edition 2024 Rust executable with help, version, and local TOML
  configuration validation in text and JSON.
- Added unit and CLI integration tests, GitHub Actions checks, and a Cargo
  dependency and license policy.
