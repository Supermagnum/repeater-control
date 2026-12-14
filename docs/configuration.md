# Configuration parameters

Default file: [`config/config.toml`](../config/config.toml)  
Installed path on a real host: `/etc/repeater-control/config.toml`

Reload at runtime (admin only):

```text
reload
```

or `reload config`. The daemon re-reads the path given by `--config`
(default `/etc/repeater-control/config.toml`).

## `[pa]` — PA temperature safety

| Key | Default | Meaning |
|-----|---------|---------|
| `alarm_c` | `45` | At or above: alarm + log |
| `shutdown_c` | `50` | At or above: TX shutdown on that module |

Constraints: `alarm_c` must be strictly less than `shutdown_c`.

After a shutdown, TX stays off until an admin runs `module <n> reset-tx`.
Cooling alone does not re-enable TX. See [`thresholds.md`](thresholds.md).

## `[battery]`

| Key | Default | Meaning |
|-----|---------|---------|
| `log_interval_secs` | `1800` | Log battery temperature/state every N seconds (30 min) |

## `[socket]`

| Key | Default | Meaning |
|-----|---------|---------|
| `path` | `/run/repeater-control/control.sock` | Unix control socket for CLI / external plugins |

## `[modules]`

| Key | Default | Meaning |
|-----|---------|---------|
| `max` | `2` | Number of modules the engine instantiates (simulation uses 2) |

Hardware backplane supports four module slots; raise `max` only when the
deployment has matching modules and FPGA attenuator LE mapping.

## `[flowgraphs]`

| Key | Default | Meaning |
|-----|---------|---------|
| `dir` | `/var/lib/repeater-control/flowgraphs` | Directory searched by `load <file> module <n>` |

In the sim harness this points at `tests/flowgraphs/`.

## Environment overrides (simulation / Docker)

| Variable | Default | Meaning |
|----------|---------|---------|
| `REPEATER_FPGA_SOCK` | `/tmp/repeater-fpga.sock` | Unix socket for the Verilator (or hardware) FPGA bridge |
| `REPEATER_REQUIRE_FPGA` | unset | If `1`, fail when the FPGA plugin cannot connect |
| `REPEATER_GR_DRY_RUN` | unset / `1` in Docker | Skip launching a live GNU Radio process; use in-process relay |
| `RUST_LOG` | unset | Tracing filter (e.g. `info`) |

## Useful admin commands

```text
status
load <file.grc> module <n>
module <n> power <watts>          # max 3.5
module <n> pa-temp <celsius>
module <n> reset-tx               # after 50 C shutdown
module <n> atten <0-255>          # RF attenuator code (FPGA bridge)
fpga status
fpga reset
reload
```

Roles: `admin` may configure and reset TX; `user` may monitor only.
See [`plugins.md`](plugins.md) for the socket JSON protocol.
