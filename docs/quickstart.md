# Local multi-provider quickstart

Run from a source checkout with Rustup, CMake, a native C toolchain and Python 3.11 or later.
For a binary archive, use the [bundled demo](install.md). Add `--top` from
an interactive terminal to attach the monitor during the demonstration.

```sh
cargo build --locked --release
export PATH="$PWD/target/release:$PATH"
waybrace check-config --config waybrace.example.toml
python3 scripts/release_lab.py demo
```

The demo checks budget denial, a 409 with one observed dispatch, a 429
for sibling keys, peer success and recovery. For individual fault results
run `python3 scripts/release_lab.py scenarios`.

To start the same gateway and mocks for manual requests, use the following
steps.

From the repository root, create a private workspace and provision separate
mock credentials. The key command emits a fresh gateway credential once.
Redirect it into a private curl header file and keep it out of shell history.

```sh
umask 077
workdir=$(mktemp -d)
cp waybrace.example.toml "$workdir/gateway.toml"
export WAYBRACE_MOCK_TOKEN="$(python3 -c 'import secrets; print("wb_mock_" + secrets.token_hex(32))')"
export WAYBRACE_ANTHROPIC_MOCK_TOKEN="$(python3 -c 'import secrets; print("wb_anthropic_" + secrets.token_hex(32))')"
export WAYBRACE_OPERATIONS_TOKEN="$(python3 -c 'import secrets; print("wb_ops_" + secrets.token_hex(32))')"
printf 'Authorization: Bearer %s\n' "$WAYBRACE_OPERATIONS_TOKEN" > "$workdir/ops.header"
waybrace check-config --config "$workdir/gateway.toml"
waybrace keys --config "$workdir/gateway.toml" create --id local \
  --alias demo --alias anthropic-demo --alias ollama-demo --alias fallback-demo \
  > "$workdir/key"
{ printf 'Authorization: Bearer '; cat "$workdir/key"; } > "$workdir/gateway.header"
rm "$workdir/key"
python3 scripts/mock_openai.py --scenario retry --seed 42 &
mock_pid=$!
waybrace serve --config "$workdir/gateway.toml" &
gateway_pid=$!
```

After both processes announce readiness, use the local endpoints.

```sh
curl --noproxy '*' -i http://127.0.0.1:8080/v1/models
curl --noproxy '*' -fsS --header "@$workdir/gateway.header" \
  http://127.0.0.1:8080/v1/models
for model in demo anthropic-demo ollama-demo fallback-demo; do
  curl --noproxy '*' -fsS --header "@$workdir/gateway.header" \
    --header 'Content-Type: application/json' \
    --data "{\"model\":\"$model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hello\"}]}" \
    http://127.0.0.1:8080/v1/chat/completions
  printf '\n'
done
curl --noproxy '*' -fsSN --header "@$workdir/gateway.header" \
  --header 'Content-Type: application/json' \
  --data '{"model":"ollama-demo","messages":[{"role":"user","content":"Hello"}],"stream":true}' \
  http://127.0.0.1:8080/v1/chat/completions
```

Try one guarded operation twice. Expect HTTP 200 followed by 409. Use
a fresh value for a new operation. [Retention and errors](reference.md#duplicate-dispatch-guard)

```sh
for i in 1 2; do
  curl --noproxy '*' -si --header "@$workdir/gateway.header" \
    --header 'Content-Type: application/json' --header 'Idempotency-Key: local-example-1' \
    --data '{"model":"demo","messages":[{"role":"user","content":"Hello"}]}' \
    http://127.0.0.1:8080/v1/chat/completions
done
```

Collect an accounted fallback request ID and inspect its completed record.
The recorder writes asynchronously. The export loop allows a bounded wait.

```sh
curl --noproxy '*' -fsS --header "@$workdir/gateway.header" \
  --header 'Content-Type: application/json' --dump-header "$workdir/reply.headers" \
  --data '{"model":"fallback-demo","messages":[{"role":"user","content":"Hello"}]}' \
  http://127.0.0.1:8080/v1/chat/completions
request_id=$(awk 'tolower($1) == "x-request-id:" { sub(/\r$/, "", $2); print $2 }' "$workdir/reply.headers")
curl --noproxy '*' -fsS --header "@$workdir/ops.header" http://127.0.0.1:9098/metrics
waybrace inspect "$request_id" --config "$workdir/gateway.toml" --output json
for attempt in $(seq 1 20); do
  if waybrace inspect "$request_id" --config "$workdir/gateway.toml" --trace \
      > "$workdir/routing.json"; then
    break
  fi
  sleep 0.1
done
waybrace replay "$workdir/routing.json" --output json
waybrace top --config "$workdir/gateway.toml"
```

Quit the monitor with `q`, then stop both processes and inspect the ledger.

```sh
kill -TERM "$gateway_pid"
wait "$gateway_pid"
kill -TERM "$mock_pid"
wait "$mock_pid" || true
unset WAYBRACE_MOCK_TOKEN WAYBRACE_ANTHROPIC_MOCK_TOKEN WAYBRACE_OPERATIONS_TOKEN
rm "$workdir/gateway.header" "$workdir/ops.header"
waybrace ledger --config "$workdir/gateway.toml" summary --output json
waybrace ledger --config "$workdir/gateway.toml" unresolved --output json
```

The first request returns `401`. The model list contains the key's allowed
aliases only. The seed-42 fixture rejects the first `demo` dispatch with HTTP
429 and answers its retry. `fallback-demo` makes two OpenAI attempts against the fixture's
deliberately unavailable model and completes through Anthropic.
