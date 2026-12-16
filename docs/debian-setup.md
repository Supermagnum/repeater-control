# Debian 13 (trixie) setup notes

## Minimal VM (amd64)

1. Install Debian 13 with SSH server only (no desktop).
2. Install build and runtime packages:

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config curl git cmake \
  gnuradio gnuradio-dev chrony libspdlog-dev pybind11-dev libsndfile1-dev \
  libgpgme-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Confirm GNU Radio 3.10.x (Debian trixie)
gnuradio-config-info --version

# gr-m17 for M17 flowgraphs: use branch `main` (GNU Radio 3.10).
# Do not use branch `3.8` (that is for GNU Radio 3.8 only).
git clone --depth 1 --branch main --recurse-submodules \
  https://github.com/M17-Project/gr-m17.git
cmake -S gr-m17 -B gr-m17/build -DCMAKE_BUILD_TYPE=Release
cmake --build gr-m17/build -j"$(nproc)"
sudo cmake --install gr-m17/build
sudo ldconfig

# Related Supermagnum OOTs (gr-nacl, gr-linux-crypto, gr-openssl, gr-opus,
# gr-qradiolink, gr-rake). Builds libsodium 1.0.22+ when needed.
# See the top-level README for links and the legal note on signatures vs encryption.
sudo ./scripts/install-gr-oots.sh
```

### Operator OpenPGP / smartcard / SSH (host machines)

Install on machines that use Nitrokey or Yubikey OpenPGP tokens for operator
identity or SSH. Not required inside the Docker simulation image.

```bash
sudo apt-get install -y --no-install-recommends \
  gnupg gpg-agent scdaemon pcscd pcsc-tools \
  pinentry-curses pinentry-tty \
  openssh-client openssh-server
sudo systemctl enable --now pcscd
```

Procedures: [`docs/operator-keys.md`](operator-keys.md). Nitrokey applet detail:
[gr-linux-crypto GnuPG integration](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md).

### Host security (fail2ban)

A repeater host that exposes SSH (or similar remote services) should run
[fail2ban](https://www.fail2ban.org/) so repeated authentication failures are
banned before they become a nuisance or a compromise path. This is host-level
hardening; it is independent of the repeater-control daemon.

On Debian:

```bash
sudo apt-get update
sudo apt-get install -y fail2ban
sudo systemctl enable --now fail2ban
```

Confirm the service is active:

```bash
systemctl status fail2ban
```

The packaged default jail set usually includes SSH (`sshd`). That is enough for
a typical first deployment. Customize jails under `/etc/fail2ban/` only when you
expose additional services or need site-specific ban times.

Hardware design (schematics, backplane):  
https://github.com/Supermagnum/SDR-repeater

Related OOT usage docs:  
https://github.com/Supermagnum/gr-linux-crypto/tree/master/docs

For a full toolchain including FPGA simulation, prefer Docker:  
`./scripts/run-docker-sim.sh` (see the top-level README).

3. Create the dedicated user and directories (or install the systemd
   `sysusers` / unit files under `packaging/systemd/`):

```bash
sudo useradd --system --home /var/lib/repeater-control --shell /usr/sbin/nologin repeater
sudo mkdir -p /etc/repeater-control /var/lib/repeater-control/flowgraphs \
  /run/repeater-control /var/log/repeater-control
sudo cp config/config.toml /etc/repeater-control/config.toml
sudo chown -R repeater:repeater /var/lib/repeater-control /run/repeater-control \
  /var/log/repeater-control
```

4. Build and install the binary, then enable the unit:

```bash
cargo build --release -p repeater-cli
sudo install -m 755 target/release/repeater-control /usr/bin/repeater-control
sudo cp packaging/systemd/repeater-control.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now repeater-control
```

The service refuses to run as root and applies hardening
(`NoNewPrivileges`, `ProtectSystem=strict`, and related options).

## riscv64

Cross-check on a riscv64 QEMU guest or via:

```bash
rustup target add riscv64gc-unknown-linux-gnu
cargo check -p repeater-cli --target riscv64gc-unknown-linux-gnu
```

CI job `riscv64` performs this check in a `debian:trixie` container.
