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

Mean Well **DRS-240-24** over Modbus RTU (RS-485 via USB adapter), 115200 8N1.

| Key | Default | Meaning |
|-----|---------|---------|
| `log_interval_secs` | `1800` | Log battery telemetry every N seconds (30 min) |
| `port` | `/dev/ttyUSB0` | Serial device for the USB–RS-485 adapter |
| `slave_id` | `131` (`0x83`) | Modbus RTU slave address |
| `poll_interval_secs` | `10` | How often the battery plugin polls the PSU |
| `nominal_ah` | `20.0` | Seed usable capacity (Ah) before self-learning converges |

Polled registers (scaling from `0x00C0`–`0x00C2`): battery V/I/temp, internal temp, input/output V/I, fault (`0x0040`), charge (`0x00B8`), and system (`0x00C3`) status. Derived flags: charging, discharging, on_battery, ac_fail.

Self-learning usable Ah: the plugin coulomb-counts `Ibat` between 24 V pack voltage anchors (~22.0 V empty, ~27.2 V full) and updates `usable_ah` with an EMA when a full charge or deep discharge cycle completes. Telemetry exposes `usable_ah`, `capacity_remaining_pct`, and `learn_cycles`.

Events: `AcFail` / `AcRestored` (FAULT_STATUS AC_FAIL), `BatteryLow` (CHG_STATUS BTNC).

Sim builds use in-process readings (no serial). Admin overrides:

```text
battery temp 25
battery state nominal
battery status
```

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

## `[[users]]` — callsigns and roles

Array of tables. Each entry is merged into the session user table on daemon
startup and on `reload`. Built-in defaults always exist unless overridden:

| Callsign | Role |
|----------|------|
| `SYSOP` | `admin` |
| `N0CALL` | `user` |

Example — add a sysop and a monitor user:

```toml
[[users]]
callsign = "LA1XYZ"
role = "admin"

[[users]]
callsign = "N1ABC"
role = "user"
```

| Key | Meaning |
|-----|---------|
| `callsign` | Single token (no whitespace); matched exactly on `login` |
| `role` | `admin` or `user` |

Callsigns are case-sensitive. Prefer uppercase amateur callsigns.

Runtime (in-memory until restart) alternatives:

- Admin shell command: `user add <callsign> <admin|user>`
- Socket op `map_identity` (bridges); see [`plugins.md`](plugins.md)

Persist durable accounts in `config.toml` so they survive restart.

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
users
user add <callsign> <admin|user>  # admin; persist in [[users]] for restarts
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
See [`plugins.md`](plugins.md) for the socket JSON protocol and
[`operator-keys.md`](operator-keys.md) for OpenPGP / SSH operator identity.
