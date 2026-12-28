# SQLite backup and recovery

Stop the gateway for the simplest coordinated backup. Keep the original
database directory intact, including any WAL and shared-memory sidecars
left by an interrupted process. Do not move the active database or remove
its lock file. Use a local filesystem protected by mode 0700.

Use SQLite's backup API to produce a coherent database snapshot. This
includes committed WAL state. A compatible online backup can use the
same API with read-only access and short, bounded work. Plan for temporary
growth and avoid running a long backup under high write pressure.

```sh
umask 077
backup_dir=$(mktemp -d)
python3 - /private/path/to/waybrace.sqlite3 "$backup_dir/waybrace.sqlite3" <<'PY'
import sqlite3
import sys
from pathlib import Path

source = Path(sys.argv[1]).resolve().as_uri() + "?mode=ro"
with sqlite3.connect(source, uri=True, timeout=5) as reader:
    with sqlite3.connect(sys.argv[2], timeout=5) as backup:
        reader.backup(backup)
        assert backup.execute("PRAGMA integrity_check").fetchone() == ("ok",)
PY
```

Restore into a fresh owner-only directory while the gateway is stopped.
Close both SQLite connections and check that the restored database is
mode 0600. Before using read-only commands on a fresh restore, create an
empty private lock file beside the database in that new directory.
For the example filename use `(umask 077 && set -C && : > waybrace.sqlite3.waybrace-lock)`.
Never replace the lock in an existing deployment. A normal writable startup
creates its own lock when absent.

Restore the matching configuration and operator-managed secrets from their
own protected store. Before resuming traffic, inspect the key registry,
current budget window, and unresolved liabilities. Startup migrates
under the owner lock and performs bounded recovery. Reservations that
never crossed the dispatch marker may be released. Attempts that crossed
it without finalization remain uncertain. Recovery preserves settled
charges and never resends a provider request.

An older backup reflects its acquisition time. Verify and reconcile any
material intervening accounting before serving from it. A restored copy
can lack later revoked keys or actual provider charges. Financial history
has no automatic retention. The operational recorder expires only its own
rows. Monitor disk capacity and retain backups appropriate to the ledger.

## Upgrade from v1.0.0

Back up before the first writable open, including offline key commands.
Migration 4 adds an initially empty guard table, indexes and triggers.
There is no way to infer client identifiers for historical attempts.
Use the new binary and a copy of the stopped ledger for a restore drill.
Compare key metadata, tenant assignments, usage, unresolved totals and
recent records within their retention period. The [upgrade check](release.md#upgrade-and-acceptance)
also compares the journal and verifies duplicate rejection after restore.

Startup releases an unmarked first reservation and its guard. A marker
without finalization becomes uncertain and keeps its guard, even if the
provider never received the POST. Reconcile only from reviewed evidence.
A closed guard can expire without changing a charge. Restoring a stale
snapshot can lose later guards or revocations. Do not roll back to an
older executable on the live file or delete migration rows. Preserve both
copies and account for all intervening activity before resuming service.
