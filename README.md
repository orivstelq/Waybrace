<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/brand/waybrace-horizontal-white-transparent.svg">
    <img src="site/brand/waybrace-horizontal-black-transparent.svg" alt="Waybrace" width="280">
  </picture>
</h1>

Waybrace is a self-hosted gateway for applications that send text chat
requests to OpenAI, Anthropic or a local Ollama server. Give each application
a gateway key and a model alias. Operators can change routing without
handing out provider credentials or restarting active streams.

One Rust process serves the OpenAI-compatible chat and model discovery
endpoints. A local SQLite ledger records each attempted dispatch. A separate
loopback listener supports authenticated inspection, a read-only [browser console](docs/operations.md#browser-console), a terminal monitor,
Prometheus metrics and optional local OTLP export.

## Local multi-provider quickstart

[Download v1.1.0](https://github.com/orivstelq/Waybrace/releases/tag/v1.1.0)
and [verify the archive](docs/install.md). To build from source, use
Rustup, CMake and a native C toolchain from the checkout.

```sh
cargo build --locked --release
target/release/waybrace check-config --config waybrace.example.toml
python3 scripts/release_lab.py demo
```

From an [extracted V1 archive](docs/install.md), run

```sh
./waybrace check-config --config waybrace.example.toml
./waybrace simulate --config waybrace.example.toml --alias demo --key local
python3 scripts/release_lab.py demo --bin ./waybrace
```

The demo needs Python 3.11 or newer. It creates temporary keys, starts
loopback providers, sends buffered and streaming requests, replays an
accounted fallback and exercises a budget denial. It also submits a guarded
request twice and runs two tenants against a slow stream. No vendor account is
required. To send your own requests, follow the [manual quickstart](docs/quickstart.md).

For a source build with Rustup, run `cargo install --locked --path .`
from the checkout. The pinned compiler is Rust 1.100.1.

## Operate the gateway

![Requests in the local console during a synthetic run](site/requests.png)

The [recorded demo](https://orivstelq.github.io/Waybrace/demo/) shows six synthetic
scenarios including duplicate rejection and tenant overload.
It runs independently of the authenticated local console.

| Task | Guide |
| --- | --- |
| Protect repeated chat submissions | [Idempotency-Key contract](docs/reference.md#duplicate-dispatch-guard) |
| Limit concurrent work across keys | [Tenant capacity](docs/budgets.md#limit-concurrent-work) |
| Connect Python and JavaScript applications | [SDK examples](docs/clients.md) |
| Check fields, limits and supported messages | [API and configuration reference](docs/reference.md) |
| Select a canary, compare revisions and roll back | [Routing policy](docs/policy.md) |
| Configure real endpoints and credentials | [Deployment](docs/configuration.md) and [security](docs/security.md) |
| Share a budget, reconcile uncertain usage and export attempts | [Tenant budgets](docs/budgets.md) and [ledger commands](docs/reference.md#ledger-and-credentials) |
| Investigate failures and inspect live capacity | [Operations](docs/operations.md) |
| Back up a stopped ledger or recover after a crash | [Recovery](docs/recovery.md) |
| Run local fault scenarios and measure overhead | [Benchmarks](docs/benchmarks.md) |

## Failure and cost boundaries

* Real upstreams permit another attempt only after a classified connection
  failure before the POST. Ambiguous responses end routing. A broken stream
  ends without a replacement or a fabricated completion. Disable automatic
  retries in the client and any proxy for billable traffic.
* Reservations use configured rates and token estimates. Missing or
  contradictory evidence can keep an attempt unresolved across restarts.
  Actual invoices can exceed the estimate.
* The operator owns the host, configuration, backups and plaintext SQLite
  storage. Only one gateway process may own a ledger. Live commercial
  interoperability and physical power-loss durability remain unverified.
* Text chat is the supported subset. Tools, multimodal content and the
  Responses API are outside it. Anthropic Messages is an upstream protocol.

## Upgrading from v1.0.0

Waybrace v1.1.0 applies migration 4 on writable open. Stop Waybrace
and [back up the ledger](docs/recovery.md) first. Existing clients can omit
the header. To protect a submission, use one random `Idempotency-Key` per
operation under the same gateway key. A duplicate at reservation returns
409 without replaying the original response. Pending liabilities keep the
guard open. Resolved identifiers expire after 24 hours. Each key can
retain [16,384 identifiers](docs/reference.md#duplicate-dispatch-guard).
Tenant concurrency caps are opt-in and require a restart.

## Upgrading from v0.1.0

Stop the gateway and [back up the ledger](docs/recovery.md). Review the
[behavior changes](CHANGELOG.md) and [migration rules](docs/budgets.md)
before opening it for writes. Existing aliases keep ordered routing
unless weights are configured. Tenant enrollment is optional and permanent
for each enrolled key.

[Website](https://orivstelq.github.io/Waybrace/) · [Brand assets](docs/branding.md) · [V1.1 verification](docs/v1.1-verification.md) · [V1.0 verification](docs/v1-verification.md) · [Specification](SPEC.md) · [Design decisions](docs/decisions.md) ·
[Contributing](CONTRIBUTING.md) · [Release checks](docs/release.md) ·
[Apache License 2.0](LICENSE)
