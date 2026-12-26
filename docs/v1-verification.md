# V1 candidate verification

## Apple Silicon

Local checks used Rust 1.100.1, Python 3.12.16 and SQLite 3.54.1 on an
Apple M2. The fixtures generated temporary credentials and loopback traffic.
No live vendor credentials or commercial inference were used.

- The debug and release suites each exercised 74 unit, 11 CLI and 53
  gateway tests. The separate ignored exposure benchmark ran explicitly.
- Migration from the verified v0.1.0 macOS archive retained four attempts,
  twelve journal entries, two keys, two operational rows and both budget
  windows. The revoked key remained unauthorized and a second owner failed.
- OpenAI Python 3.76.1 and JavaScript 7.82.1 exercised model discovery,
  buffered and streaming calls across the OpenAI, Anthropic and Ollama
  fixtures. The twelve attempts settled. A stopped SQLite backup passed
  integrity checking and the restored ledger returned the same summary.
- The fault suite exercised 19 scenarios. The separate demo recorder
  verified trace replay, actual dispatch counts and ledger totals on four
  fresh ledgers. The stress run issued 240 requests with 24 workers.
  Overload and budget denials were expected in that run.
- Chromium exercised login, filtering, selection, refresh, logout, all
  four console views, scenario selection, direct refresh and reset at the
  Pages project path. Narrow tables scroll independently. An axe scan
  checked applicable WCAG A and AA rules at desktop and mobile widths.
  Automated checks do not establish accessibility conformance.
- Rendering the supplied Inter Medium wordmark and the outlines at
  2240 × 720 produced the same ink bounds. Both standalone symbol files
  matched their approved source bytes. Opposite ink colors have identical
  alpha channels in the transparent raster exports.

## Exposure query comparison

Run `cargo test --release --locked --bin waybrace benchmark_exposure -- --ignored --nocapture`.
The fixture alternates the original and indexed statements on the same
snapshot and verifies equal integer totals. The following medians use
500,000 historical rows, 1,000 current-day rows, 192 open attempts,
10 warmups and 100 timed queries per statement. The scopes use the day
and state indexes with an additional key constraint for the per-key case.

| Revision | Instance, original / indexed | Key, original / indexed |
| --- | ---: | ---: |
| Main before integration, 8c3124b | 316.208 / 196.291 µs | 62.958 / 12.708 µs |
| V1 candidate, 1b8e0dd | 319.542 / 199.208 µs | 63.208 / 13.000 µs |

These measurements cover local ledger queries only. They establish no
commercial throughput or invoice guarantee. See the [benchmark procedure](benchmarks.md)
and [release checks](release.md) for the remaining platform-specific gates.
