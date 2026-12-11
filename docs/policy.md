# Routing and policy changes

A gateway key grants access to aliases. An alias defines which destinations
can receive a request, its request limits and how the gateway chooses a
primary. Use separate aliases and persistent key permissions when two
teams must not share the same destination set.

## Try a canary

Copy the example to a private directory. Save a second copy alongside it
as `candidate.toml`. Replace the entire `[gateway.models.demo]` section
in the second copy with the following table.

```toml
[gateway.models.demo]
local_only = true
deadline_ms = 8000
max_cost_micro = 6000
routes = [
    { target = "openai", model = "mock-text", weight_bps = 9500 },
    { target = "anthropic", model = "mock-claude", weight_bps = 500 },
    { target = "ollama", model = "mock-ollama" },
]
```

```sh
waybrace check-config --config candidate.toml
waybrace diff-config --config gateway.toml --candidate candidate.toml
waybrace simulate --config candidate.toml --alias demo --key local
```

Use the public key ID assigned at creation, never the bearer credential.
These commands read local files only. Simulation assumes authorization,
request compatibility, healthy providers and sufficient capacity and budget.
It reports the bucket, primary and explicit fallback chain. Inspect a real
request to see live exclusions. A diff lists alias names and whether fixed
settings changed. It omits credentials, digests, paths and endpoint values.

Without weights, use the declared order. With weights, positive integer
basis points must sum to 10,000. The first four bytes of SHA-256 over
`waybrace/cohort/1`, alias and key ID, separated by NUL bytes, form a
big-endian unsigned integer. Its remainder modulo 10,000 selects one
cumulative interval. In the example buckets 0 through 9499 go to OpenAI,
the rest go to Anthropic. Only unweighted entries serve as fallbacks, in
declaration order. An unselected canary never receives failover traffic.
The distribution is over keys. A single busy key can dominate request volume.
Changing order, weights, key ID or alias can change the assignment.

## Limits

* `deadline_ms` must be positive and no longer than the global request
  timeout. The clock starts at parsed headers. The global limit bounds
  reading the body until the alias is known. At that point the alias can
  only shorten the remaining budget. A stalled connection can close
  before an HTTP error reaches the client.
* `max_cost_micro` is a nonnegative cap on the sum of attempt estimates
  for one request. Each attempt must also fit the current instance, key
  and optional [tenant budget](budgets.md). Exceeding any cap ends routing
  with HTTP 403. Actual charges can exceed estimates.
* `buffered_only = true` rejects streaming requests before admission.
  All routes must support the request shape. Text chat is the supported
  capability. Unsupported tools and multimodal input fail validation.
* `local_only = true` rejects any public HTTPS target in this alias.
  Loopback controls the immediate destination. A local server may itself
  forward data. The gateway cannot attest to geography or data retention.

## Change and rollback

On Linux or macOS, keep the last known good file alongside the active one.
Use the PID of the gateway you started. The two files must be on the same
filesystem for atomic replacement. Keep the directory owner-only.

```sh
umask 077
backup=$(mktemp ./gateway.previous.XXXXXX)
cp gateway.toml "$backup" &&
  mv candidate.toml gateway.toml &&
  kill -HUP "$gateway_pid"
```

Check the `x-waybrace-policy` response header on a successful authenticated
`GET /v1/models` against the diff's `to` field. The revision hashes the
parsed model table only. It does not identify prices, binaries or registry
state. Use info logging for `policy_activated` and warning logging for
`policy_invalid` or `policy_restart_required`. Logs are best effort.

The gateway checks the full file and accepts changes only within existing
model entries. Alias names, listeners, provider definitions, credentials,
keys, prices, telemetry, budgets and global limits require a restart.
A rejected change leaves the active snapshot intact. Correct the file
before restarting. A request retains the snapshot it acquired at header
acceptance. Breakers, rate buckets, permits and the database stay live.

To roll back, validate the saved file and replace the active file again.
Keep the backup for investigation.

```sh
waybrace check-config --config "$backup" &&
  restore=$(mktemp ./gateway.restore.XXXXXX) &&
  cp "$backup" "$restore" &&
  mv "$restore" gateway.toml &&
  kill -HUP "$gateway_pid"
```

Verify the original revision on a new request. This rolls back policy only.
Existing charges, key revocations and tenant assignments persist.

## Retry boundary

Before dispatch an open breaker or saturated target can be skipped. For
`local_ollama` and `public_https`, only a classified connector failure
before sending the POST permits another attempt. A reset, timeout, HTTP
error including 429 or 5xx, malformed body or stream error after dispatch
ends routing. A dispatch marker can still retain financial exposure on
connection failure. Review [recovery](recovery.md) before reconciliation.

Use `mock` only for nonbillable synthetic endpoints. This mode exercises
broader retry and fallback scenarios. All modes stop after provider
completion or downstream commitment. No attempt restarts a partial stream.
Retries double the delay and add deterministic jitter of up to 25 percent
within the configured maximum. An applicable numeric Retry-After can
increase the wait. The total attempt cap and request deadline still apply.

Disable automatic retries in clients and proxies for billable requests.
The gateway returns `x-should-retry: false` on server errors and HTTP 408.
Clients may ignore the header or lose the response. A new inbound request
has a new identity. Waybrace cannot deduplicate independent submissions.
