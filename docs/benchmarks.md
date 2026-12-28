# Local benchmarks and stress tests

See the [v1.1 results](v1.1-verification.md#performance) and
[per-run measurements](v1.1-benchmarks.csv).

## V1.1 reproduction

Use Rust 1.100.1 and Python 3.12. Build each revision separately with
`cargo build --locked --release`. Save the binaries as `$baseline` and
`$candidate` and run both with the v1.1 source harness on the same host.
The following example uses five pairs, reversing the order on even rounds.
Run without other builds or benchmarking jobs.

```sh
set -e
out=$(mktemp -d)
for i in 1 2 3 4 5; do
  for version in $(if [ $((i%2)) -eq 1 ]; then echo baseline candidate; else echo candidate baseline; fi); do
    bin="$baseline"
    if [ "$version" = candidate ]; then bin="$candidate"; fi
    python3 scripts/release_lab.py benchmark --samples 500 --workers 8 --repetitions 1 \
      --bin "$bin" > "$out/pair-$i-$version.json"
  done
done
python3 scripts/release_lab.py benchmark --admission --samples 500 --workers 8 \
  --repetitions 5 --bin "$candidate" > "$out/admission.json"
cargo test --release --locked --bin waybrace benchmark_exposure -- --ignored --nocapture
```

The second pass compares unguarded requests with unique guarded operations,
tenant budgets with and without a 16-slot tenant cap, and both controls
together. Warmups use distinct identifiers. One active client key sends all
measured work. The tenant fault scenario separately exercises competing
keys. Check HTTP outcomes, actual receipts, durable markers and stored trace
counts before comparing latency. Counts for markers and records include
12 warmups. Client timings and throughputs exclude them.

## Historical measurements

The workload is synthetic. Measurements use the optimized Waybrace binary
on an Apple M2 with 8 logical CPUs and macOS 27.2.1 (arm64), built with
Rust 1.100.1. The client, gateway, Python mock, and file-backed SQLite
database share the host. No commercial model service participates.

```sh
cargo build --locked --release
python3 scripts/release_lab.py scenarios
python3 scripts/release_lab.py stress --samples 240 --workers 24
python3 scripts/release_lab.py benchmark --samples 120 --workers 8 --repetitions 3
```

### Paired macOS runs

Use the same 0.2.0 harness for both binaries. Pass `--bin PATH` after
`benchmark` to select each executable. Run the published 0.1.0 first and
then the 0.2.0 build. The client uses Python 3.12.16 and the gateway uses
four Tokio workers, 16 request slots and SQLite WAL with FULL synchronization.
Each row covers three fresh runs of 12 sequential warmups and 120 measured
requests. Each request opens a loopback connection. All 4,320 measured
requests returned 200 with one observed upstream dispatch per request.
Each mediated run recorded 132 durable markers including warmup.

Times are client-observed milliseconds through body completion. Each
column reports the median of the three run statistics except RSS, the
maximum gateway lifetime peak from wait4. CPU is measured gateway process
time in seconds during the workload from ps. Disk counts SQLite files
after stop. The direct row leaves an idle gateway running. Recording
enables operational trace storage. The tenant pool option is off.

| Version | Scenario | Workers | Requests/s | p50 | p95 | p99 | Peak MiB | CPU s | KiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.1.0 | direct | 1 | 3382.6 | 0.254 | 0.348 | 0.659 | 11.89 | 0.0 | 88 |
| 0.1.0 | nonstream | 1 | 774.4 | 1.2 | 1.68 | 2.396 | 14.59 | 0.1 | 280 |
| 0.1.0 | stream | 1 | 703.9 | 1.26 | 2.081 | 2.594 | 14.67 | 0.12 | 280 |
| 0.1.0 | concurrent | 8 | 1064.6 | 3.9 | 15.64 | 71.388 | 15.53 | 0.11 | 284 |
| 0.1.0 | ledger_contention | 16 | 977.5 | 10.174 | 14.332 | 98.885 | 16.38 | 0.11 | 284 |
| 0.1.0 | recording | 8 | 662.5 | 8.115 | 28.26 | 71.617 | 15.97 | 0.12 | 432 |
| 0.2.0 | direct | 1 | 3301.6 | 0.284 | 0.353 | 0.407 | 12.25 | 0.0 | 108 |
| 0.2.0 | nonstream | 1 | 845.5 | 1.117 | 1.485 | 1.793 | 14.42 | 0.1 | 300 |
| 0.2.0 | stream | 1 | 825.9 | 1.176 | 1.465 | 1.814 | 14.52 | 0.1 | 300 |
| 0.2.0 | concurrent | 8 | 1013.8 | 3.518 | 7.115 | 91.271 | 15.75 | 0.1 | 304 |
| 0.2.0 | ledger_contention | 16 | 960.9 | 8.973 | 18.681 | 74.323 | 16.12 | 0.1 | 308 |
| 0.2.0 | recording | 8 | 654.7 | 7.342 | 28.637 | 45.144 | 16.11 | 0.12 | 452 |

The single-worker buffered median exceeded the direct mock median by
0.833 ms in the newer build and 0.946 ms in the older one. These are
differences between independent medians, including durable writes. The
eight-worker p99 rose from 71.388 to 91.271 ms and throughput fell from
1,064.6 to 1,013.8 requests/s. Ledger contention p95 also rose. Short
measurement periods, shared CPU and a small sample of tail events limit
the comparison. Do not infer production capacity or real model latency.

### Fault and stress workload

The new stress harness sends a known over-budget request in an opening
wave of eight, then saturates the remaining slots. A 240-request run
returned 27 successes, 194 global capacity denials, four key capacity
denials and 15 budget denials. All five subsequent probes were rate
limited. The mock saw 35 requests against 35 dispatch markers. The ledger
retained 27 settled and eight uncertain attempts. Active gauges and held
target permits returned to zero. A separate shutdown during streaming
left one dispatch attributable for recovery. Counts depend on scheduling.

The 19 scenarios include partial and malformed streams, cancellation,
timeouts, breaker recovery and synthetic retries. Real-mode ambiguity,
crash boundaries, tenant contention and reload under traffic are exercised
by the Rust suite. Run both harnesses before release.

Eight-worker p99 ranged from 51.044 to 91.620 ms on the previous release
and 66.597 to 94.486 ms on the newer build. The added schema increased
the stopped database by 20 KiB in most scenarios.
