# Install Waybrace

Download the archive for your host and its matching `.sha256` sidecar
from [Waybrace v1.1.0](https://github.com/orivstelq/Waybrace/releases/tag/v1.1.0).
Before opening a v1.0.0 ledger, stop the gateway and
[back up the database](recovery.md#upgrade-from-v100). Migration 4 adds
duplicate-dispatch guards on the first writable open. Keep the original
backup for recovery. Never run an older binary against the upgraded file.
Use an empty directory. Verify the checksum before extracting. A checksum
detects damage but cannot authenticate an untrusted download.

On Apple Silicon macOS, run the following commands.

```sh
set -e
shasum -a 256 -c waybrace-v*-aarch64-apple-darwin.tar.gz.sha256
tar -xzf waybrace-v*-aarch64-apple-darwin.tar.gz
```

On Linux x86-64 with glibc 2.36 or later, use these commands.

```sh
set -e
sha256sum -c waybrace-v*-x86_64-unknown-linux-gnu.tar.gz.sha256
tar -xzf waybrace-v*-x86_64-unknown-linux-gnu.tar.gz
```

Earlier releases such as v0.1.0 supplied a combined `SHA256SUMS` instead
of individual sidecars. For those archives, run `shasum -a 256 ARCHIVE`
on macOS or `sha256sum ARCHIVE` on Linux and compare the result to the
matching filename in `SHA256SUMS`. Stop if they differ.

## First request

From the extracted directory, verify the executable and the example.
The optional demo uses Python 3.11 or newer with its standard library.
The gateway itself needs no Python environment.

```sh
./waybrace --version
./waybrace check-config --config waybrace.example.toml
python3 scripts/release_lab.py demo --bin ./waybrace
```

The demo starts loopback fixtures on temporary ports, provisions a test
key and sends buffered and streaming chat requests. It checks authenticated
model discovery, fallback, inspection, replay and repeated reconciliation.
A guarded repeat returns 409. A separate workload holds one tenant slot
while another pool completes a request.
The final three reports deliberately exercise a broken stream, a 403 budget
denial and recovery after a 503. A successful run exits zero. The test
ledger and credentials exist only for the run. Add `--top` in an interactive
terminal to inspect traffic and press `q` to complete the checks.

If configuration validation reports a missing file, change to the directory
containing `waybrace.example.toml` and repeat the commands. If the demo
rejects the template, extract the verified archive into a new directory.
Keep deployment changes in a separate file. If loopback ports are blocked,
allow local connections between the test processes and rerun the demo.
The older v0.1.0 archive omitted the demo scripts.

## Persistent installation

Keep the executable and configuration separate. Start with a fresh
owner-only directory. Choose another directory if this one already exists.

```sh
umask 077
mkdir -p "$HOME/.local/share"
mkdir "$HOME/.local/share/waybrace" &&
  cp waybrace.example.toml "$HOME/.local/share/waybrace/gateway.toml"
```

The example uses synthetic prices and mock endpoints. Follow the
[repository quickstart](https://github.com/orivstelq/Waybrace#local-multi-provider-quickstart)
to provision credentials and run a persistent instance. Before enabling
public HTTPS targets, check system CA roots, configure reviewed prices,
and set explicit budgets. Back up a stopped ledger before upgrading.
See [recovery](https://github.com/orivstelq/Waybrace/blob/main/docs/recovery.md).

## Build from source

Install Rustup, a native C compiler and CMake. From the release source,
run `cargo install --locked --path .`. Rustup selects the pinned toolchain.
For a native release archive, use Python 3.12 and a clean checkout, then
run `sh scripts/build-candidate.sh dist`.

## Optional Linux container

The Docker runtime uses uid and gid 10001 and the persistent directory
`/var/lib/waybrace`. Use a trusted Linux host-network deployment with
loopback listeners. Ordinary container port publishing cannot reach a
listener bound only to container loopback.

Resolve secrets through the configured environment references. Put the
absolute ledger path `/var/lib/waybrace/waybrace.sqlite3` in a read-only
configuration mount readable by uid 10001. Provision keys while the
serving process is stopped. Build from the source directory.

```sh
docker build -t waybrace:local .
docker volume create waybrace-data
docker run --rm --network host --read-only \
  --tmpfs /tmp:rw,noexec,nosuid,size=16m --cap-drop ALL \
  --security-opt no-new-privileges \
  --env WAYBRACE_MOCK_TOKEN --env WAYBRACE_ANTHROPIC_MOCK_TOKEN \
  --env WAYBRACE_OPERATIONS_TOKEN \
  --mount type=bind,src="$PWD/gateway.toml",dst=/etc/waybrace.toml,readonly \
  --mount type=volume,src=waybrace-data,dst=/var/lib/waybrace \
  waybrace:local serve --config /etc/waybrace.toml
```

For a bind-mounted database directory, arrange ownership for uid 10001 and
mode 0700 before starting the container. Never move or remove the lock file
while the gateway is active.
