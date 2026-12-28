#!/usr/bin/env python3
"""Verify database upgrades from historical milestones and released ledgers."""
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

from release_lab import Lab, WAIT, ready, request


def snapshot(directory):
    with sqlite3.connect(directory/"waybrace.sqlite3") as conn:
        versions = [v for v, in conn.execute("SELECT version FROM _sqlx_migrations ORDER BY version")]
        tables = ("gateway_keys","budget_windows","attempts","ledger_journal","ledger_clock")
        if 2 in versions:
            tables += ("operational_records",)
        if 3 in versions:
            tables += ("tenant_keys","tenant_admissions")
        if 4 in versions:
            tables += ("dispatch_guards",)
        return versions, {table:conn.execute(f"SELECT * FROM {table} ORDER BY rowid").fetchall()
                          for table in tables}


def backup(directory, name):
    restored = directory/name
    restored.mkdir(mode=0o700)
    target = restored/"waybrace.sqlite3"
    target.touch(mode=0o600)
    source = (directory/target.name).as_uri() + "?mode=ro"
    with closing(sqlite3.connect(source, uri=True)) as db, closing(sqlite3.connect(target)) as copy:
        db.backup(copy)
        assert copy.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert not copy.execute("PRAGMA foreign_key_check").fetchall()
    assert target.stat().st_mode & 0o777 == 0o600
    assert snapshot(restored) == snapshot(directory)
    config = restored/"gateway.toml"
    config.write_text((directory/config.name).read_text())
    return config


def wait_for_record(fixture, request_id):
    assert request_id is not None
    deadline = time.monotonic() + WAIT
    while time.monotonic() < deadline:
        if any(record["request_id"] == request_id for record in fixture.snapshot()["recent"]):
            return
        time.sleep(.015)
    raise AssertionError("Historical request did not persist before the fixture deadline")


def verify(old, new, milestone):
    with tempfile.TemporaryDirectory(prefix="waybrace-upgrade-") as temporary:
        directory=Path(temporary)
        fixture=Lab(old,directory,observe=milestone!="M3")
        old_config=fixture.config.read_text().replace('\nmode = "local_ollama"','')
        if milestone == "v1.0.0":
            old_config += '\n[ledger.tenants.lab]\nkeys=["synthetic","revoked"]\nlimit_micro=50000\n'
        fixture.config.write_text(old_config)
        try:
            fixture.start()
            success=fixture.chat()
            if milestone!="M3":
                wait_for_record(fixture, success.request_id)
            fallback=fixture.chat("fallback-demo")
            assert (success.status,fallback.status)==(200,200)
            if milestone!="M3":
                wait_for_record(fixture, fallback.request_id)
            fixture.stop_gateway()
            revoked=fixture.command("keys","create","--id","revoked","--alias","demo").decode().strip()
            fixture.command("keys","revoke","--id","revoked")
            before_versions, before=snapshot(directory)
            expected = {"M3":[1], "v1.0.0":[1,2,3]}.get(milestone, [1,2])
            assert before_versions == expected
            if 3 in expected:
                assert len(before["tenant_keys"]) == 2 and len(before["tenant_admissions"]) == 4
            assert any(row["state"] == "uncertain" for row in fixture.records())
            backup(directory, "previous")
            assert len(before["attempts"])==4
            assert len(before["budget_windows"])>=2
            if milestone!="M3":
                assert len(before["operational_records"])==2
            fixture.bin=new
            fixture.gateway=subprocess.Popen([new,"serve","--config",fixture.config],env=fixture.env,
                stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            ready(fixture.gateway,"Listening on ")
            assert request(fixture.data_port,"/v1/models",fixture.key).status==200
            assert request(fixture.data_port,"/v1/models",revoked).status==401
            owned=subprocess.run([new,"serve","--config",fixture.config],env=fixture.env,
                capture_output=True,timeout=WAIT)
            assert owned.returncode==1 and b"already owned" in owned.stderr
            fixture.stop_gateway()
            after_versions, after=snapshot(directory)
            assert after_versions==[1,2,3,4]
            assert all(after[table]==rows for table,rows in before.items())
            if milestone=="M3":
                assert after["operational_records"]==[]
            fixture.serve()
            assert fixture.chat(guard="backup-fixture").status == 200
            fixture.stop_gateway()
            count = fixture.mock_count()
            fixture.config = backup(directory, "restored")
            fixture.serve()
            assert fixture.chat(guard="backup-fixture").status == 409
            assert request(fixture.data_port,"/v1/models",revoked).status == 401
            fixture.stop_gateway()
            assert fixture.mock_count() == count
            # The rejected duplicate may append its own operational trace.
            versions, restored = snapshot(fixture.config.parent)
            assert versions == after_versions
            for table, rows in snapshot(directory)[1].items():
                if table == "operational_records":
                    assert restored[table][:len(rows)] == rows
                else:
                    assert restored[table] == rows
            print(json.dumps({"source":milestone,"backup_restore":True,"restored_duplicate":409,"migrations_before":before_versions,
                              "migrations_after":after_versions,"unchanged_rows":{t:len(rows) for t,rows in before.items()},
                              "historical_active_key":True,"revocation_preserved":True,
                              "second_owner_rejected":True},sort_keys=True))
        finally:
            fixture.close()


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to enable checks")
    if len(sys.argv)==3:
        previous,candidate=[Path(p).resolve(strict=True) for p in sys.argv[1:]]
        version=subprocess.check_output([previous,"--version"],text=True,timeout=WAIT)
        assert version.strip() in ("waybrace 0.1.0","waybrace 1.0.0")
        verify(previous,candidate,"v" + version.split()[1])
    elif len(sys.argv)==4:
        m3,m4,candidate=[Path(p).resolve(strict=True) for p in sys.argv[1:]]
        verify(m3,candidate,"M3")
        verify(m4,candidate,"M4")
    else:
        raise SystemExit("usage: verify-upgrade.py (PREVIOUS_BINARY | M3_BINARY M4_BINARY) CANDIDATE_BINARY")
