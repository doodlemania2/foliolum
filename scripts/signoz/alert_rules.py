"""SigNoz alert rules for Foliolum, as code. Applied by name by apply_alert_rules.py.

They read the log lines the backup container ships over OTLP (deploy/backup/backup.sh):
``service.name = foliolum-backup``, an ERROR line "foliolum backup FAILED" when a run fails, and an
INFO line "foliolum backup ok" when a run succeeds. No other service reports that name, so no
environment filter is needed.

Contract details learned in the sibling repos:

* Every query returns a ``ts`` column and a ``value`` column. Without ``ts`` the evaluator logs
  ``query result is nil`` while the same query returns rows through the query API.
* ``value`` must be a signed integer or a float. ``if(...)`` is UInt8, which the evaluator skips,
  so it is wrapped in toInt32().
* Threshold ``op: '1'`` is Above and cannot be inverted, so "no success" is a 0/1 flag that is
  above 0 when the success line is missing, aggregated with no GROUP BY so that zero matching rows
  still yield one row.
* The log table keeps its timestamp as raw nanoseconds.
"""

TS = "fromUnixTimestamp64Nano({{.start_timestamp_nano}}) AS ts"
LOG_WINDOW = "timestamp >= {{.start_timestamp_nano}} AND timestamp <= {{.end_timestamp_nano}}"
BACKUP_LOGS = f"""FROM signoz_logs.distributed_logs_v2
WHERE {LOG_WINDOW}
  AND resources_string['service.name'] = 'foliolum-backup'"""

RUNBOOK = (
    "ssh doodlessd 'docker ps --filter name=foliolum-backup; docker logs --tail 80 foliolum-backup'"
)

RULES = [
    {
        "name": "Foliolum - Backup failed",
        "severity": "warning",
        "alert_type": "LOGS_BASED_ALERT",
        "target": 0,
        "eval_window": "30m0s",
        "frequency": "5m0s",
        "intent": "the Foliolum database backup logged an ERROR",
        "description": (
            "The daily Foliolum backup (pg_dump into restic) failed. Accounts, parishes and shared "
            f"templates live only in that database, so treat it as real. Runbook: {RUNBOOK}. Usual "
            "causes: the bucket credentials in backup.env, foliolum-db down, or a locked restic "
            "repository (restic unlock). Re-run by hand: ssh doodlessd 'docker exec foliolum-backup "
            "/usr/local/bin/backup.sh'."
        ),
        "query": f"""SELECT {TS}, toInt32(count()) AS value
{BACKUP_LOGS}
  AND severity_text = 'ERROR'""",
    },
    {
        "name": "Foliolum - Backup silent",
        "severity": "warning",
        "alert_type": "LOGS_BASED_ALERT",
        "target": 0,
        "eval_window": "26h0m0s",
        "frequency": "15m0s",
        "intent": "no 'foliolum backup ok' in 26 hours",
        "description": (
            "The backup has not reported success in over a day: the container is not running, the "
            "stack failed over without it, or it cannot reach the log relay. Runbook: "
            f"{RUNBOOK}. It runs daily at BACKUP_AT (08:45 UTC) and needs OTEL_AUTH_HEADER in "
            "backup.env. Check the newest snapshot with restic snapshots --tag foliolum."
        ),
        "query": f"""SELECT {TS}, toInt32(if(count() = 0, 1, 0)) AS value
{BACKUP_LOGS}
  AND body = 'foliolum backup ok'""",
    },
]
