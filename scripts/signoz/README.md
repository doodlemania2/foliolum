# SigNoz alert rules

Foliolum's alert rules, kept as code. `alert_rules.py` defines them; `apply_alert_rules.py` writes
them to SigNoz by name (report-only unless `--apply`) and never touches a rule it does not define.
Each rule carries `labels.source = foliolum` and `labels.managed_by = scripts/signoz/apply_alert_rules.py`.

| Rule | Fires when | Window |
| --- | --- | --- |
| Foliolum - Backup failed | the backup container logs an ERROR (`foliolum backup FAILED`) | 30 min, checked every 5 |
| Foliolum - Backup silent | no `foliolum backup ok` line in 26 hours | 26 h, checked every 15 min |

The backup runs once a day (`BACKUP_AT`, 08:45 UTC), so 26 hours allows for one late run before
the silent rule speaks. Both page the notification channel `ntfy-foliolum` (ntfy topic `foliolum`).
The channel, the query address and the API key belong to the fleet coordinator; the script stops
if the channel is missing.

```sh
SIGNOZ_URL=... SIGNOZ_API_KEY=... python3 scripts/signoz/apply_alert_rules.py --check   # queries, would-fire
SIGNOZ_URL=... SIGNOZ_API_KEY=... python3 scripts/signoz/apply_alert_rules.py --apply   # write
```

Run `--check` before `--apply`: SigNoz accepts a rule with broken SQL and then never fires it.
