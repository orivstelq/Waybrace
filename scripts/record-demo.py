"""Capture four synthetic operational inspections without client or provider payloads."""
import json
from pathlib import Path
import sys
import time

from release_lab import lab, request, ROOT, WAIT, PROMPT


def capture(binary, name, streaming, status, count):
    with lab(binary, scenario=name, delay=120) as fixture:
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
        budget = fixture.snapshot()["budget"]
        rows, actual, marked = fixture.attributable()
        assert actual == marked == count == len(rows) == len(inspection["accounting"])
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
        data = json.dumps({"inspection": inspection, "budget": budget}, indent=2)
        for secret in [fixture.key, fixture.ops_key, PROMPT, "mock réplica", "mock Anthropic reply",
                       str(fixture.directory), "wb_mock_", "wb_anthropic_", "wb_dev_"]:
            if secret in data:
                raise ValueError("Unexpected private material in recording")
        return data


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True)
    for case in [("success", False, 200, 1), ("rate-fallback", False, 200, 3),
                 ("postcommit", True, 200, 1), ("budget", False, 403, 0)]:
        data = capture(binary, *case)
        (ROOT / "site" / "demo" / f"{case[0]}.json").write_text(data + "\n")
