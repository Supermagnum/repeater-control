# PA temperature thresholds

Thresholds are stored in `/etc/repeater-control/config.toml`:

```toml
[pa]
alarm_c = 45
shutdown_c = 50
```

| Condition | Behaviour |
|-----------|-----------|
| below `alarm_c` | Log PA temperature every 30 minutes only |
| at or above `alarm_c` | Alarm + log entry |
| at or above `shutdown_c` | TX shutdown on that module + alarm + log |

After a TX shutdown, transmission stays disabled until an admin runs:

```text
module <n> reset-tx
```

The reset is logged. Cooling alone does not re-enable TX.

## Changing thresholds

1. Edit `/etc/repeater-control/config.toml` as root (or via your config management).
2. Ensure `alarm_c` is strictly less than `shutdown_c`.
3. Reload without restarting the daemon:

```text
reload
```

or:

```text
reload config
```

Only users with the **admin** role may reload configuration. The daemon
re-reads the file at the configured `--config` path (default
`/etc/repeater-control/config.toml`).

## Battery logging

Battery temperature and state are logged every 30 minutes (configurable via
`[battery] log_interval_secs`). Admins can set simulated values in the sim
build:

```text
battery temp 25
battery state nominal
```
