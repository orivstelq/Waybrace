# Native release candidates

Use a clean checkout at a reviewed commit and the pinned Rust toolchain.
Confirm that CI passed for this exact revision. Packaging needs Python 3.12,
a native C toolchain and `file`. Cargo registry publication is disabled.

## Website and brand checks

Run `python3 scripts/check-brand.py` to verify the master paths and output
dimensions. The archive contains [the artwork](branding.md) and its guide.
The public site lives in `site/`. Serve that directory at the project path,
including the trailing slash for `demo/`. It contains only static files.

Run `python3 scripts/record-demo.py target/release/waybrace` to replace
the six synthetic recordings after validating replay and ledger totals.
Run `scripts/check-browser.py` with Playwright and Chromium against the
same binary to test the local console and the project path. Pass
`--capture` to refresh the screenshot. Set `AXE_JS` to a local axe-core script to check WCAG A and AA rules at each layout checkpoint. Review any changes before publishing.

## Build and inspect

On Apple Silicon macOS, create a fresh output directory for each revision.

```sh
set -eu
candidate=$(git rev-parse HEAD)
out="dist/$candidate"
sh scripts/build-candidate.sh "$out"
(cd "$out" && shasum -a 256 -c ./*.sha256)
```

The build script also supports native Linux x86-64. Build on a glibc 2.36
host for the stated Linux compatibility floor. Use `sha256sum -c ./*.sha256`
on Linux. Packaging refuses to overwrite an existing candidate of the same
version and target. Use a fresh output directory for an independent rebuild.

The package version comes from Cargo.toml. The packager checks the native
format, version, target inventory and notices. It normalizes tar metadata
using the Git commit time and verifies the extracted files against their
inputs. A pattern scan checks for gateway credentials, common provider
and GitHub tokens, and private key material. Review the actual contents
as well. The packager runs the shipped demo with an isolated home directory
and a minimal environment before exposing the archive and its sidecar.

The archive contains the following records.

* `BUILD.json` identifies the source revision, target, version, executable
  SHA-256 and Cargo.lock SHA-256. Use the build script or the workflow
  below to establish the link between source and binary. A manifest
  alone cannot prove how an arbitrary executable was built.
* `SBOM.json` uses the [CycloneDX 1.6 JSON format](https://cyclonedx.org/docs/1.6/json/)
  for the target's Cargo normal and build dependencies. Each checksum
  identifies a crate source archive. This inventory excludes the operating
  system, compiler, container packages and Python interpreter.
* `THIRD_PARTY_NOTICES.txt` collects notices from the selected dependencies,
  including bundled native source notices where available.

## Linux workflow

Pushes to the V1 release branch build an isolated Linux candidate. The
manual workflow accepts a branch and requires its current commit as
input. Run it only from an authorized source branch. The workflow file must
already exist on the default branch. The job uses GitHub-hosted Linux,
requires read access to repository contents and stores artifacts for seven
days. Treat workflow output and uploaded artifacts in a public repository
as public. Never supply provider credentials or private configuration.
The workflow publishes no Git tag, release, image or registry package.

```sh
candidate=$(git rev-parse HEAD)
branch=$(git branch --show-current)
gh workflow run candidate.yml --ref "$branch" -f candidate="$candidate"
```

The workflow checks the supplied SHA against the triggering commit and
checkout. It builds with the pinned Debian Bookworm images, tests the
unprivileged runtime against loopback mocks and extracts the binary,
notices and inventory to package the same executable. Before upload it
checks dynamic dependencies and glibc symbol versions, verifies both
historical Linux archives against pinned SHA-256 values, runs the upgrade
drills below and exercises the extracted scenarios, stress and benchmark
commands. Updates from Debian
package repositories can vary between builds. Archive normalization alone
does not establish reproducible native builds.

## Upgrade and acceptance

Extract the verified archives for the previous release and the candidate
into different empty directories. Run the migration check from the
candidate source checkout. Supply paths to the two executables.

```sh
python3 scripts/verify-upgrade.py "$previous/waybrace" "$candidate_dir/waybrace"
cd "$candidate_dir"
./waybrace check-config --config waybrace.example.toml
python3 scripts/release_lab.py demo --bin ./waybrace
python3 scripts/release_lab.py scenarios --bin ./waybrace
python3 scripts/release_lab.py stress --bin ./waybrace
python3 scripts/release_lab.py benchmark --bin ./waybrace
```

Run the two-binary check with both v1.0.0 and v0.1.0. It creates a temporary
database including
settled and uncertain attempts, a revoked key and recorded requests.
It starts the candidate, checks the new migration, compares historical
rows including any enrolled tenants, and tests access and exclusive ownership.
It checks SQLite backups before and after upgrade, starts the restored
candidate and retries a guarded POST. For earlier fixtures, run
`python3 scripts/verify-upgrade.py M3_BINARY M4_BINARY CANDIDATE_BINARY`.

Stress starts with eight requests, including one valid 4 KiB prompt whose
estimated reservation exceeds the entire synthetic budget. It checks for
a 403 and zero attempts for that request before applying the remaining
load at the selected worker count. The historical v0.1.0 burst could
exhaust global capacity before testing budget admission.

The benchmark reports the gateway process lifetime peak RSS on macOS and
Linux from `wait4` in KiB, including startup, warmup and shutdown.
The direct mock run leaves the gateway idle. The separate post-load RSS
sample and measured CPU time use `ps`. Record compiler and build flags
alongside the binary hash, workload and results.

## Release review

Compare both extracted manifests with the reviewed commit and lockfile.
Retain the exact verified archives, checksums, test logs, benchmark output,
SBOMs and review findings through release approval. Download workflow
evidence before the retention deadline. Tag the same verified commit,
then attach both original archives and their individual checksum files
to the approved release. Do not rebuild between verification and upload.
The current checksums are unsigned. Verify published downloads against
the retained hashes and repeat the installation exercise.
