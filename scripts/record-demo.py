"""Capture synthetic operational inspections without client or provider payloads."""
import json
from pathlib import Path
import sys
import time

from release_lab import lab, request, ROOT, WAIT, PROMPT, tenant_workload


def capture(binary, name, streaming, status, count):
    plan = {"duplicate":"postcommit", "tenant":"saturation"}.get(name,name)
    tenant = name == "tenant"
    with lab(binary, scenario=plan, delay=1500 if tenant else 120,
             pooled=tenant, tenant_cap=1 if tenant else None) as fixture:
        evidence = {}
        if name == "duplicate":
            first = fixture.chat(stream=True, guard="recorded-request")
            assert first.status == 200 and first.aborted
            fixture.stop_gateway()
            fixture.serve()
            reply = fixture.chat(guard="recorded-request")
            assert fixture.metric("duplicate_requests_total") == 1
            evidence = {"original_status":first.status,"aborted":first.aborted}
        elif tenant:
            evidence, reply = tenant_workload(fixture)
        else:
            reply = fixture.chat(stream=streaming)
        assert reply.status == status and reply.aborted == streaming
        path = "/v1/requests/" + reply.request_id
        deadline = time.monotonic() + WAIT
        while True:
            inspection = json.loads(request(fixture.ops_port, path, fixture.ops_key).data)
            if inspection["trace"]:
                break
            if time.monotonic() >= deadline:
                raise TimeoutError("Missing operational recording")
            time.sleep(.01)
        trace = inspection["trace"]
        replay = request(fixture.ops_port, path + "/trace", fixture.ops_key)
        assert replay.status == 200 and json.loads(replay.data) == trace
        assert trace["http_status"] == status
        path = fixture.directory/"trace.json"
        path.write_bytes(replay.data)
        verified = fixture.command("replay", path, "--output", "json", configured=False)
        assert json.loads(verified)["status"] == "ok"
        budget = fixture.snapshot()["budget"]
        rows, actual, marked = fixture.attributable()
        assert actual == marked == count == len(rows)
        own = [r for r in rows if r["request_id"] == reply.request_id]
        assert len(inspection["accounting"]) == len(own)
        if name == "duplicate":
            assert not own and rows[0]["state"] == "uncertain"
            evidence.update(dispatches=actual, markers=marked)
        elif tenant:
            assert len(own)==1 and own[0]["state"] == "settled"
        else:
            assert len(own) == count
        assert budget["settled_micro"] == sum(r["charge_micro"] or 0 for r in rows)
        assert budget["unresolved_micro"] == sum(r["reserved_micro"] for r in rows
                                                  if r["state"] in ("dispatched", "uncertain"))
        if name == "budget":
            assert fixture.metric("budget_denials_total") == 1
        if name == "postcommit":
            assert rows[0]["state"] == "uncertain" and trace["committed"]
        if name == "rate-fallback":
            assert [r["target"] for r in rows] == ["openai", "openai", "anthropic"]
            assert fixture.metric("retries_total") == fixture.metric("fallbacks_total") == 1
        data = json.dumps({"inspection": inspection, "budget": budget, **({"workload":evidence} if evidence else {})}, indent=2)
        for secret in [fixture.key, fixture.ops_key, PROMPT, "mock réplica", "mock Anthropic reply",
                       str(fixture.directory), "recorded-request", "wb_mock_", "wb_anthropic_", "wb_dev_"]:
            if secret in data:
                raise ValueError("Unexpected private material in recording")
        return data


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True)
    for case in [("success", False, 200, 1), ("rate-fallback", False, 200, 3),
                 ("postcommit", True, 200, 1), ("budget", False, 403, 0),
                 ("duplicate", False, 409, 1), ("tenant", False, 200, 3)]:
        data = capture(binary, *case)
        (ROOT / "site" / "demo" / f"{case[0]}.json").write_text(data + "\n")
