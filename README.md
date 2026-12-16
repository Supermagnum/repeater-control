# repeater-control

Control system for a multi-module amateur radio SDR repeater. Rust core with
plugins, Debian 13 (trixie) simulation (no RF hardware required), and FPGA
attenuator gateware for the 3U backplane.

Hardware specifications and KiCad sources live in a separate repository:

- **[Supermagnum/SDR-repeater](https://github.com/Supermagnum/SDR-repeater)** — modular SDR repeater mechanical/electrical design (backplane, modules, FPGA pinout).

This repository ([Supermagnum/repeater-control](https://github.com/Supermagnum/repeater-control))
is the **software and simulation** stack that runs on the host (Milk-V / Debian)
and talks to that hardware: control daemons, plugins, GNU Radio flowgraph
orchestration, FPGA attenuator bridge, and safety monitoring.

## Table of contents

1. [Legal note (GnuPG / encryption on amateur radio)](#legal-note-gnupg--encryption-on-amateur-radio)
2. [Status and test results](#status-and-test-results)
3. [Workspace](#workspace)
4. [Requirements (GNU Radio and OOT modules)](#requirements-gnu-radio-and-oot-modules)
5. [Quick start (host)](#quick-start-host)
6. [Terminal UI](#terminal-ui)
7. [Full simulation in Docker](#full-simulation-in-docker-recommended)
8. [Safety highlights](#safety-highlights)
9. [Configuration and pins](#configuration-and-pins)
10. [FPGA (LFE5UM-25F-6BG381)](#fpga-lfe5um-25f-6bg381)
11. [Linux time integration (gpsd + chrony)](#linux-time-integration-gpsd--chrony)
12. [Optional: SDR frequency discipline](#optional-sdr-frequency-discipline)
13. [GNSS receiver comparison](#gnss-receiver-comparison-summary)
14. [Software stack](#software-stack)
15. [Authenticated remote control](#authenticated-remote-control)
16. [Adding sysop / callsign users](#adding-sysop--callsign-users)
17. [Operator OpenPGP keys (Nitrokey / Yubikey / SSH)](#operator-openpgp-keys-nitrokey--yubikey--ssh)
18. [License](#license)

## Legal note (GnuPG / encryption on amateur radio)

It is allowed to use GnuPG / PGP signatures on radio because the signature
itself is in clear text. On the other hand, encryption is in many countries not
allowed on radioamateur bands. It is the user's responsibility that these laws
are followed.

This stack can use authentication and integrity features from
[gr-linux-crypto](https://github.com/Supermagnum/gr-linux-crypto) (for example
cleartext signatures and key management). Obscuring the payload on amateur
allocations may be unlawful where you operate. Compliance is entirely the
operator's responsibility; the software does not enforce local regulations.

Further reading in gr-linux-crypto:

- [Usage notes](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/USAGE.md)
- [GnuPG integration (includes legal section)](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md)
- [Usage flowchart](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/USAGE_FLOWCHART.md)
- [Architecture](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/architecture.md)
- [Examples](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/examples.md)
- [Docs index](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/README.md)

## Status and test results

Latest full Docker simulation report (unit, integration, FPGA selftest /
bitstream, telemetry snapshot):

- **[docs/test-results.md](docs/test-results.md)**

CI runs on Debian trixie (fmt, clippy, unit, integration, riscv64 check). See
[`.github/workflows/ci.yml`](.github/workflows/ci.yml). After a local full sim
run (`./scripts/run-docker-sim.sh`), that same report file is refreshed.

## Workspace

| Path | Role |
|------|------|
| `crates/core` | Engine, safety, sessions, plugin API, socket protocol |
| `crates/cli` | `repeater-control` daemon and client |
| `crates/tui` | `repeater-tui` SSH-friendly admin terminal UI |
| `crates/sim` | Simulation harness and integration tests |
| `plugins/gnss` | GNSS time source (gpsd; simulated in sim builds) |
| `plugins/timeserver` | chrony NTS/NTP time source |
| `plugins/battery` | Mean Well DRS-240-24 Modbus telemetry into SafetyMonitor |
| `plugins/gnuradio` | Flowgraph load/run and ZMQ relay helpers |
| `plugins/fpga` | RF attenuator control via Unix-socket bridge |
| `fpga/` | Attenuator gateware, Verilator bridge, nextpnr build |
| `config/` | Default `config.toml` and `fpga_pins.toml` |
| `tests/flowgraphs/` | NFM / M17 test `.grc` files (ZMQ I/O) |

## Requirements (GNU Radio and OOT modules)

| Component | Version / branch | Notes |
|-----------|------------------|-------|
| Debian | 13 (trixie) | Simulation and CI base |
| GNU Radio | **3.10.x** (trixie package, currently 3.10.12) | From apt; **supported** sim/CI path |
| [gr-m17](https://github.com/M17-Project/gr-m17) | branch **`main`** | Targets GNU Radio 3.10 |
| gr-m17 `3.8` branch | Do **not** use | Only for GNU Radio 3.8 |

### Related GNU Radio OOT dependencies

These out-of-tree modules are part of the supported SDR / crypto / voice stack
used with this control software. Install them with
[`scripts/install-gr-oots.sh`](scripts/install-gr-oots.sh) (Debian trixie /
GNU Radio 3.10). The Docker sim image builds them after gr-m17.

| Repository | Default branch | Role |
|------------|----------------|------|
| [gr-nacl](https://github.com/Supermagnum/gr-nacl) | `master` | libsodium / NaCl-style crypto blocks (needs libsodium **1.0.22+**) |
| [gr-linux-crypto](https://github.com/Supermagnum/gr-linux-crypto) | `master` | Kernel crypto, keyring, GnuPG/Nitrokey helpers, GDSS key source |
| [gr-openssl](https://github.com/Supermagnum/gr-openssl) | `master` | OpenSSL 3 symmetric / AEAD blocks |
| [gr-opus](https://github.com/Supermagnum/gr-opus) | `main` | Opus encode/decode blocks |
| [gr-qradiolink](https://github.com/Supermagnum/gr-qradiolink) | `main` | QRadioLink modems, M17, DSSS/GDSS-related blocks |
| [gr-rake](https://github.com/Supermagnum/gr-rake) | `main` | RAKE receiver blocks |

Usage documentation for authentication and key handling lives in
[gr-linux-crypto docs](https://github.com/Supermagnum/gr-linux-crypto/tree/master/docs)
([USAGE.md](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/USAGE.md),
[gnupg_integration.md](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md)).

The Docker image and CI clone gr-m17 with `--branch main --recurse-submodules`.
GNU Radio 4.0 and related frontends may appear elsewhere in the wider SDR
ecosystem; they are **not** the production/sim baseline for this repository.

## Quick start (host)

```bash
cargo test --workspace
cargo run -p repeater-cli -- --help
```

Optional GNU Radio OOTs (after `gnuradio` / `gnuradio-dev` are installed):

```bash
sudo ./scripts/install-gr-oots.sh
```

## Terminal UI

`repeater-tui` is a separate client process that talks to a running daemon over
the same Unix-socket JSON protocol as the CLI. It is suitable for SSH sessions.

![repeater-tui main screen](docs/screenshots/tui.png)

```bash
# against a live daemon (default socket from config.toml)
cargo run -p repeater-tui -- --callsign SYSOP

# mock status without a daemon (layout / screenshot check)
cargo run -p repeater-tui -- --demo

# force ASCII borders when the locale is not UTF-8
cargo run -p repeater-tui -- --ascii --demo
```

| Key | Action |
|-----|--------|
| Up / Down (or k / j) | Move menu selection |
| Tab | Cycle RF / config actions on the current page |
| Enter | Open confirm dialog for the selected RF action |
| y / n (or Esc) | Confirm or cancel an RF-changing command |
| q | Quit |

Left pane: Modules, Frequencies, Users, Logs, Time/GNSS, System. Right pane:
live status (temperature, PA, SWR sparkline, module state, GNSS). Bottom:
scrolling event log. Any command that changes RF or configuration requires
confirmation before it is sent.

## Full simulation in Docker (recommended)

Builds GNU Radio, gr-m17 (`main`), the Supermagnum OOT modules above, Rust,
Yosys/nextpnr/Verilator, runs unit + integration + FPGA selftest + bitstream,
and writes the report to [`docs/test-results.md`](docs/test-results.md):

```bash
./scripts/run-docker-sim.sh
# equivalent:
docker compose build && docker compose run --rm sim all
```

Runs as non-root user `repeater` inside `debian:trixie`.

## Safety highlights

- Max RF power **3.5 W** per module
- PA alarm at **45 C**, TX shutdown at **50 C** (configurable)
- After shutdown, TX stays off until admin `module <n> reset-tx`
- Time source fallback: GNSS → remote GNSS → timeserver
- Frequency conflict: two modules cannot share the same TX frequency
- Battery / PSU telemetry via Mean Well DRS-240-24 (Modbus); events such as
  AC fail and battery-low feed SafetyMonitor

## Configuration and pins

| Topic | Document |
|-------|----------|
| PA / battery / socket / modules | [`docs/configuration.md`](docs/configuration.md), [`config/config.toml`](config/config.toml) |
| Threshold behaviour | [`docs/thresholds.md`](docs/thresholds.md) |
| FPGA pins, changing LOCATE lines | [`docs/fpga-programming.md`](docs/fpga-programming.md), [`config/fpga_pins.toml`](config/fpga_pins.toml), [`fpga/backplane.lpf`](fpga/backplane.lpf) |
| Plugins and socket protocol | [`docs/plugins.md`](docs/plugins.md) |
| Simulation details | [`docs/simulation.md`](docs/simulation.md) |
| Debian install / host hardening (fail2ban) | [`docs/debian-setup.md`](docs/debian-setup.md) |
| **Latest Docker test report** | **[`docs/test-results.md`](docs/test-results.md)** |

## FPGA (LFE5UM-25F-6BG381)

Minimal gateware drives the RF attenuator (`RF_ATT_DATA`, `RF_ATT_CLK`, LE1–LE8).
Module mapping: 1→LE1/LE2, 2→LE3/LE4, 3→LE5/LE6, 4→LE7/LE8.

```bash
make -C fpga selftest   # Verilator bridge
make -C fpga bit        # yosys → nextpnr-ecp5 --um-25k --package CABGA381 --speed 6 → ecppack
```

Simulation bridge socket: `REPEATER_FPGA_SOCK` (default `/tmp/repeater-fpga.sock`).
Hardware pinout and mechanical design: [SDR-repeater](https://github.com/Supermagnum/SDR-repeater).

---

## Linux time integration (gpsd + chrony)

On a deployed host, GNSS timing is expected to follow this path. This repository
integrates with that stack through the `gnss` (gpsd) and `timeserver` (chrony)
plugins; the control engine falls back GNSS → remote GNSS → timeserver and logs
every switch.

```text
  GNSS receiver (UART/USB)
        |
        v
     gpsd  -----------> SHM (shared memory)
        |
        +---> /dev/pps0 (kernel PPS, if available)
                    |
                    v
                 chrony  -----> system clock
                    |
                    +---------> optional NTP/NTS server for peers
```

### chrony example (`/etc/chrony/chrony.conf`)

```text
# Prefer GPS shared-memory + PPS when present
refclock SHM 0 accuracy 1e-1 delay 0.2 refid GPS
refclock PPS /dev/pps0 lock GPS refid PPS

# Allow LAN clients to sync from this host (adjust as needed)
allow 192.168.0.0/16

# Step the clock if offset is large at start
makestep 1.0 3
```

With a good outdoor antenna and a stable PPS lock, chrony can present
**Stratum 1** quality to clients.

### gpsd setup (outline)

```bash
sudo apt-get install -y gpsd gpsd-clients
```

Typical `/etc/default/gpsd` knobs: device path (USB/UART GNSS), `GPSD_OPTIONS`
including PPS where supported, and enabling the gpsd service. Exact device
nodes depend on the receiver and USB mapping on the Milk-V / Debian host.

### Verifying

```bash
cgps -s                  # live GNSS fix from gpsd
chronyc sources -v       # which refs chrony is using
chronyc tracking         # offset, stratum, leap status
```

### Tie-in to this repo

| Plugin | Role |
|--------|------|
| `plugins/gnss` | Production: gpsd-backed time source; sim: in-process toggle (`gnss status`, `gnss set available …`) |
| `plugins/timeserver` | chrony NTS/NTP as last-resort source (`timeserver status` / `ntp status`) |

See [`docs/plugins.md`](docs/plugins.md) and [`docs/simulation.md`](docs/simulation.md).

---

## Optional: SDR frequency discipline

Two common approaches (hardware choices live in
[SDR-repeater](https://github.com/Supermagnum/SDR-repeater)):

| Approach | Idea | Notes |
|----------|------|-------|
| **A — Software PPM (recommended)** | Measure LO offset vs GNSS/timebase; apply PPM correction in the SDR / flowgraph path | No extra 10 MHz distribution; suits this software-centric control stack |
| **B — Hardware 10 MHz reference** | Disciplined oscillator / GPSDO feeds a 10 MHz ref into RF hardware | Cleaner RF absolute accuracy when the RFIC accepts it |

Many open RFICs use **32/36 MHz** references rather than 10 MHz. The discipline
path for those modules is still undecided at the hardware level; treat the table
above as guidance and follow SDR-repeater for normative RF module decisions.
This control repo does not own RFIC reference-clock gateware.

---

## GNSS receiver comparison (summary)

For host-side timing (gpsd / chrony / this project's `gnss` plugin), typical
options:

| Feature | u-blox NEO-M9N | u-blox ZED-F9T |
|---------|----------------|----------------|
| Focus | Multi-band GNSS, good general PVT | Timing-oriented; high-quality PPS |
| PPS quality | Good | Excellent (timing product) |
| Cost / availability | Usually lower / easier | Higher |
| Fit for repeater time | Adequate for many sites | Preferred when Stratum-1-class PPS matters |

**Recommendation:** prefer a timing-class receiver (e.g. ZED-F9T or equivalent)
when the site will advertise NTP/NTS to peers or needs tight RF discipline.
NEO-M9N-class modules remain reasonable for development and less demanding
deployments. Antenna quality usually dominates chipset choice.

---

## Software stack

### Host OS

Target host context: **Milk-V Megrez** (or similar) running **Debian 13
(trixie)**. The same sources are expected to build for **riscv64**; CI includes a
riscv64 check. Never run the daemon as root — use the `repeater` system user
and hardened systemd unit (see [`docs/debian-setup.md`](docs/debian-setup.md)).

### GNU Radio (supported path)

| Item | This repo |
|------|-----------|
| Baseline | GNU Radio **3.10.x** from Debian trixie |
| M17 OOT | [gr-m17](https://github.com/M17-Project/gr-m17) branch **`main`** |
| Crypto / voice OOTs | [gr-nacl](https://github.com/Supermagnum/gr-nacl), [gr-linux-crypto](https://github.com/Supermagnum/gr-linux-crypto), [gr-openssl](https://github.com/Supermagnum/gr-openssl), [gr-opus](https://github.com/Supermagnum/gr-opus), [gr-qradiolink](https://github.com/Supermagnum/gr-qradiolink), [gr-rake](https://github.com/Supermagnum/gr-rake) |
| Role | Per-module `.grc` load/run via `plugins/gnuradio`; sim uses ZMQ I/O test graphs under `tests/flowgraphs/` |

Ecosystem note: GNU Radio 4.0, VOLK tuning, and newer frontends are relevant to
the broader SDR world and may inform future ports. They are **not** claimed as
the supported simulation or CI baseline here.

### Related user-facing SDR tools (ecosystem)

These applications are **optional tools around** a repeater site or lab PC; this
repository does not implement them. They can complement monitoring and
development alongside `repeater-control`.

| Tool | Role | Notes |
|------|------|-------|
| GQRX | Simple RX GUI | Easy spectrum / demod check |
| SDRangel | Multi-channel SDR workstation | Heavier; many plugins |
| QRadioLink / [gr-qradiolink](https://github.com/Supermagnum/gr-qradiolink) | Digital / analog voice focus | GNU Radio based |
| SDR++ | Modern multiplatform GUI | Good general RX |
| OpenWebRX+ | Browser-based multi-user RX | Useful for remote listeners |

**Recommended combination for lab work with this stack:** Debian 3.10 + gr-m17
`main` plus the Supermagnum OOTs above for the repeater flowgraphs controlled by
this daemon; optionally GQRX or SDR++ on a separate SDR for spectrum sanity
checks; OpenWebRX+ only if you want web listeners (not part of the control path).

### Radio mode identification (gr-ident)

Mode/protocol identification for RF occupancy is related work in the wider
project space. Normative hardware and mode notes belong in
[SDR-repeater](https://github.com/Supermagnum/SDR-repeater). This repository
does not currently ship a dedicated `gr-ident` document or crate; treat
identification as optional frontend/flowgraph concern unless/until documented
here.

### ZeroMQ IPC

In **this** repo, ZeroMQ is used for **GNU Radio flowgraph audio/payload relay**
in simulation and integration tests (`plugins/gnuradio`: per-module RX-out /
TX-in endpoints, in-process relay when `REPEATER_GR_DRY_RUN` is set). See
[`docs/simulation.md`](docs/simulation.md) and `tests/flowgraphs/`.

Hardware-facing daemons, HT module bridges, or gr-ht13g-style messaging — if
documented — belong with the hardware project
([SDR-repeater](https://github.com/Supermagnum/SDR-repeater)). This repo does not
currently include separate ZeroMQ message-catalog docs; do not assume
hardware-daemon IPC specs live here.

---

## Authenticated remote control

This repository **is** the repeater control software:
[Supermagnum/repeater-control](https://github.com/Supermagnum/repeater-control).

### What is implemented in-tree today

- **Unix-socket control protocol** (newline-delimited JSON): login, logout,
  command, map_identity, ping. Default path
  `/run/repeater-control/control.sock`. Details:
  [`docs/plugins.md`](docs/plugins.md).
- **Roles:** `admin` may configure and reset TX; `user` may monitor.
- **CLI:** `repeater-control` daemon, one-shot client, and interactive shell
  (`crates/cli`).
- **Safety and telemetry path:** PA thresholds, module power limits, FPGA
  attenuator commands, and battery plugin → SafetyMonitor.

### Related / planned authentication design

Signed OTA remote control, hardware tokens (e.g. Nitrokey),
[gr-linux-crypto](https://github.com/Supermagnum/gr-linux-crypto) primitives,
and long-term audit/key management are part of the **intended authenticated
remote-control design** for field sites. They are **not** claimed as fully
shipped features of this tree unless code and docs here say otherwise.
Hardware-facing OTA norms may also be described in
[SDR-repeater](https://github.com/Supermagnum/SDR-repeater). Prefer the Unix
socket + role model for local/admin automation today.

See also the [legal note](#legal-note-gnupg--encryption-on-amateur-radio) and
[gr-linux-crypto GnuPG integration](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md).

### Control command surface (design ↔ CLI)

Remote-style command names from the wider design map onto existing admin/CLI
concepts as follows:

| Design command | In-tree / CLI equivalent | Notes |
|----------------|--------------------------|-------|
| `SET_PWR` | `module <n> power <watts>` | Hard max **3.5 W** |
| `GET_TEMP` / PA temp | `module <n> pa-temp <c>` (sim inject) / `status` | Alarm 45 C, shutdown 50 C |
| `GET_BATTERY` | `battery status` (+ `battery poll` when configuring) | Mean Well DRS-240-24 via `plugins/battery`; SafetyMonitor logging |
| TX re-enable after thermal trip | `module <n> reset-tx` | Required after 50 C shutdown |
| Attenuator | `module <n> atten <0-255>`, `fpga status` | Via FPGA plugin / bridge |
| Config reload | `reload` | Admin only |
| Time sources | `gnss status`, `timeserver status` | Fallback chain as above |

Useful admin lines (see also [`docs/configuration.md`](docs/configuration.md)):

```text
status
users
user add <callsign> <admin|user>
load <file.grc> module <n>
module <n> power <watts>
module <n> pa-temp <celsius>
module <n> reset-tx
module <n> atten <0-255>
battery status
fpga status
reload
```

External bridges (Fluxer, Mumble, Discord, …) can speak the socket protocol and
map identities to callsign + role without living inside the daemon process.

---

## Adding sysop / callsign users

Built-in accounts (always present unless overridden by the same callsign):

| Callsign | Role |
|----------|------|
| `SYSOP` | `admin` |
| `N0CALL` | `user` |

### Durable: `config.toml`

Edit `/etc/repeater-control/config.toml` (or the path passed to `--config`):

```toml
[[users]]
callsign = "LA1XYZ"
role = "admin"

[[users]]
callsign = "N1ABC"
role = "user"
```

Then restart the daemon or run `reload` as an admin. Entries are merged into
the session table; a matching callsign overrides the built-in role. Details:
[`docs/configuration.md`](docs/configuration.md).

### Runtime (until restart)

As an admin session (CLI shell or `repeater-tui`):

```text
user add LA1XYZ admin
users
```

Bridges can also use socket `map_identity` (see [`docs/plugins.md`](docs/plugins.md)).
Runtime-only users are lost on restart unless also listed under `[[users]]`.

Login example after adding:

```bash
cargo run -p repeater-cli -- shell --callsign LA1XYZ
# or
cargo run -p repeater-tui -- --callsign LA1XYZ
```

---

## Operator OpenPGP keys (Nitrokey / Yubikey / SSH)

Host-side packages and procedures for OpenPGP on Nitrokey / Yubikey, public-key
export/import between repeaters, and SSH identity via `gpg-agent`:

- **Full guide:** [`docs/operator-keys.md`](docs/operator-keys.md)
- **Debian package list:** [`docs/debian-setup.md`](docs/debian-setup.md)
  (section *Operator OpenPGP / smartcard / SSH*)
- **Host SSH hardening:** [`docs/debian-setup.md`](docs/debian-setup.md)
  (section *Host security (fail2ban)*) — install and enable fail2ban on
  hosts that expose SSH
- **Radio / GnuPG policy and Nitrokey detail:**
  [gr-linux-crypto `gnupg_integration.md`](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md)
  and the [legal note](#legal-note-gnupg--encryption-on-amateur-radio)

Short path:

1. Install `gnupg`, `gpg-agent`, `scdaemon`, `pcscd`, `pcsc-tools`,
   `pinentry-curses` / `pinentry-tty`, and OpenSSH on the operator host.
2. Enable `pcscd`; set `disable-ccid` in `~/.gnupg/scdaemon.conf` when needed.
3. Generate keys on-card with `gpg --card-edit --expert` / `generate`.
4. Export public keys (`gpg --export --armor`) and import them on peer sites;
   private keys stay on the token.
5. Enable `enable-ssh-support` in `gpg-agent.conf`, point `SSH_AUTH_SOCK` at
   `gpgconf --list-dirs agent-ssh-socket`, and install
   `gpg --export-ssh-key FINGERPRINT` into `authorized_keys`.

SSH authenticates the Linux account. Map the human operator to a daemon
callsign separately via [`[[users]]`](#adding-sysop--callsign-users). The Docker
sim image does not install smartcard packages.

---

## License

GPL-3.0-or-later. Test flowgraph provenance: `tests/flowgraphs/SOURCES.md`.
