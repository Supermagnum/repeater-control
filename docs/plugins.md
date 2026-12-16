# Plugins

The control system supports two plugin styles:

1. **In-process** Rust plugins implementing the `Plugin` trait (registered at
   build time via cargo features / engine registration).
2. **External** processes that speak a newline-delimited JSON protocol over the
   Unix control socket. They may be written in any language and cannot crash
   core.

The user/role model (`callsign` + `admin` | `user`) is exposed to both so
bridges (Fluxer, Mumble, Discord, …) can map external identities to callsigns
and roles.

## In-process plugin

Implement `repeater_core::plugin::Plugin`:

```rust
use repeater_core::error::Result;
use repeater_core::event::Event;
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};

pub struct HelloPlugin;

impl Plugin for HelloPlugin {
    fn name(&self) -> &str {
        "hello"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        ctx.logs.info("hello plugin ready");
        Ok(())
    }

    fn handle_command(
        &mut self,
        cmd: &Command,
        user: &UserInfo,
    ) -> Result<Option<PluginResponse>> {
        match cmd {
            Command::Raw { line } if line == "hello" => {
                Ok(Some(PluginResponse::ok(format!(
                    "hello {}",
                    user.callsign
                ))))
            }
            _ => Ok(None), // not handled; try next plugin / builtins
        }
    }

    fn on_event(&mut self, _event: &Event) -> Result<()> {
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        Ok(())
    }
}
```

Register it when building the engine:

```rust
engine.register_plugin(Box::new(HelloPlugin))?;
```

Required in-tree plugins live under `plugins/`:

- `gnss` — GNSS time (gpsd; simulated in sim builds)
- `timeserver` — NTS/NTP via chrony
- `gnuradio` — load/run `.grc` flowgraphs per module
- `fpga` — RF attenuator via Unix-socket bridge (`module <n> atten`, `fpga status`)

## External (socket) plugin

Connect to the Unix socket (default `/run/repeater-control/control.sock`).
Each request and response is one JSON object followed by `\n`.

### Login

```json
{"op":"login","callsign":"SYSOP"}
```

```json
{"status":"ok","message":"logged in as SYSOP","session_id":"...","user":{"callsign":"SYSOP","role":"admin"}}
```

### Run a command

```json
{"op":"command","session_id":"...","line":"status"}
```

Useful monitor commands (message + optional JSON `data`): `status`, `users`,
`logs`, `gnss status`, `timeserver status`, `battery status`, `fpga status`.
The `repeater-tui` client polls these over the same socket.

### Map an external identity (admin)

```json
{
  "op": "map_identity",
  "session_id": "...",
  "external_id": "discord:12345",
  "callsign": "N0CALL",
  "role": "user"
}
```

### Minimal Python example

```python
import json, socket

sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
sock.connect("/run/repeater-control/control.sock")

def rpc(obj):
    sock.sendall((json.dumps(obj) + "\n").encode())
    buf = b""
    while b"\n" not in buf:
        buf += sock.recv(4096)
    return json.loads(buf.split(b"\n", 1)[0])

login = rpc({"op": "login", "callsign": "SYSOP"})
sid = login["session_id"]
print(rpc({"op": "command", "session_id": sid, "line": "status"}))
```

Operations: `login`, `logout`, `map_identity`, `command`, `ping`.
