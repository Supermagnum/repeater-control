# Operator OpenPGP keys (Nitrokey / Yubikey / SSH)

Practical Debian 13 (trixie) setup for generating OpenPGP keys on hardware
tokens, sharing public keys between repeater sites, and using those keys for
SSH authentication. For radio-side signature vs encryption rules and
gr-linux-crypto helpers, see the [legal note in the README](../README.md#legal-note-gnupg--encryption-on-amateur-radio)
and
[gr-linux-crypto GnuPG integration](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md).

Hardware smartcard packages are for **host / operator machines**. The Docker
simulation image does not need `pcscd` / tokens to run tests.

## Packages (Debian 13)

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  gnupg \
  gpg-agent \
  scdaemon \
  pcscd \
  pcsc-tools \
  pinentry-curses \
  pinentry-tty \
  openssh-client \
  openssh-server
```

Optional GUI pinentry (desktop operators): `pinentry-gnome3` or `pinentry-qt`.

Enable the PC/SC daemon:

```bash
sudo systemctl enable --now pcscd
```

Avoid CCID conflicts between `pcscd` and GnuPG's scdaemon (common with Nitrokey):

```bash
mkdir -p ~/.gnupg
chmod 700 ~/.gnupg
echo "disable-ccid" >> ~/.gnupg/scdaemon.conf
gpg-connect-agent "SCD KILLSCD" /bye || true
```

Verify the token is visible:

```bash
pcsc_scan -n
gpg --card-status
```

## GnuPG agent and SSH support

Create or edit `~/.gnupg/gpg-agent.conf`:

```text
pinentry-program /usr/bin/pinentry-curses
enable-ssh-support
default-cache-ttl 3600
max-cache-ttl 7200
```

On a headless Milk-V / repeater host, `pinentry-curses` or `pinentry-tty` is
appropriate. Reload the agent:

```bash
gpg-connect-agent reloadagent /bye
export GPG_TTY="$(tty)"
export SSH_AUTH_SOCK="$(gpgconf --list-dirs agent-ssh-socket)"
```

Add those exports to the operator shell profile (`~/.bashrc` or equivalent) so
SSH uses `gpg-agent` instead of `ssh-agent`.

## Key generation on Nitrokey / Yubikey

Private keys stay on the token. Prefer generating on-card rather than importing
a software secret key.

1. Insert the token and confirm `gpg --card-status`.
2. Enter the card editor:

```bash
gpg --card-edit --expert
```

3. Typical interactive sequence (prompts vary by firmware / OpenPGP applet):

```text
gpg/card> admin
gpg/card> passwd          # set Admin PIN and User PIN if still factory defaults
gpg/card> name            # cardholder name / preferred language
gpg/card> key-attr        # choose algorithm (RSA 2048/3072/4096 or ECC)
gpg/card> generate        # create signature / encryption / authentication keys
gpg/card> quit
```

Factory PIN defaults differ by vendor (often User `123456`, Admin `12345678`).
Change them before production use. Detailed Nitrokey Brainpool / applet notes
live in
[gr-linux-crypto `gnupg_integration.md`](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md).

After generation:

```bash
gpg --card-status
gpg --list-secret-keys --keyid-format long
```

Secret key stubs show as card-backed (`>c` / similar markers depending on GnuPG
version); the private material is not extractable from the token.

## Export and import between repeaters

Only **public** keys should be copied between sites. Private material remains on
each operator token.

### Export public key

```bash
# Replace FINGERPRINT with the 40-hex fingerprint from gpg --list-keys
gpg --export --armor FINGERPRINT > callsign-pubkey.asc
```

### Import on another repeater / operator host

```bash
gpg --import callsign-pubkey.asc
gpg --list-keys
# Optionally mark trusted for local policy:
# gpg --edit-key FINGERPRINT
#   trust
#   quit
```

Distribute `.asc` files over a trusted channel (USB, existing SSH, out-of-band
handoff). Do not put private key backups on shared repeater disks unless your
site policy explicitly requires soft keys (hardware tokens are preferred).

### Authentication subkey for SSH

List the keygrip of the **authentication** capability key:

```bash
gpg --list-keys --with-keygrip
```

Enable that grip for SSH:

```bash
echo KEYGRIP >> ~/.gnupg/sshcontrol
gpg-connect-agent updatestartuptty /bye
ssh-add -L
```

Or export an OpenSSH-format public key derived from the OpenPGP auth key:

```bash
gpg --export-ssh-key FINGERPRINT > callsign-ssh.pub
```

Install that line into the target account's `~/.ssh/authorized_keys` on the
repeater (or into a Match/AuthorizedKeysFile drop-in). SSH then challenges the
token via `gpg-agent`; the operator enters the User PIN when prompted.

## Using keys for SSH identity

Recommended path for operators and inter-repeater admin access:

1. Packages and `pcscd` as above.
2. OpenPGP auth key on Nitrokey / Yubikey.
3. `enable-ssh-support` in `gpg-agent.conf`.
4. `SSH_AUTH_SOCK` pointed at `gpgconf --list-dirs agent-ssh-socket`.
5. Public key from `gpg --export-ssh-key` in `authorized_keys` on each host.

Example login:

```bash
export GPG_TTY="$(tty)"
export SSH_AUTH_SOCK="$(gpgconf --list-dirs agent-ssh-socket)"
ssh -o IdentitiesOnly=yes repeater@repeater-host
```

`repeater-tui` and the CLI talk to the local Unix control socket after SSH
lands on the host; they do not replace SSH authentication. Map the human
operator to a daemon callsign/role separately (see
[Adding sysop / callsign users](../README.md#adding-sysop--callsign-users)).

## Relation to repeater-control roles

| Concern | Mechanism |
|---------|-----------|
| SSH login to the host | OpenSSH + OpenPGP auth key / `authorized_keys` |
| Daemon admin vs monitor | `[[users]]` in `config.toml` or `user add` / `map_identity` |
| OTA / radio signatures | gr-linux-crypto + site policy; encryption may be unlawful on amateur allocations |

## See also

- [`docs/debian-setup.md`](debian-setup.md) — host packages including GnuPG/smartcard and fail2ban
- [`docs/configuration.md`](configuration.md) — `[[users]]` table
- [gr-linux-crypto GnuPG integration](https://github.com/Supermagnum/gr-linux-crypto/blob/master/docs/gnupg_integration.md)
