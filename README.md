# desktop-kit

[![CI](https://github.com/AnisAbdellatif/desktop-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/AnisAbdellatif/desktop-kit/actions/workflows/ci.yml)

OS calls for remote-desktop helpers and desktop agents, in one Rust crate (`desktop-kit`, imported
as `desktop_kit`): screen capture, displays, windows, keyboard input and layouts, UI Automation,
and launching processes as SYSTEM in a user's session, including answering UAC prompts.

It is a library of plain function calls with plain return types. It has no transport, no auth, no
JSON API, no policy and no threads. Your program keeps its own binary, protocol and decisions.

Used by [CometDesk](https://github.com/AnisAbdellatif/cometdesk)'s agent and by an in-guest helper
for driving Windows VMs.

Edition 2024, MSRV 1.88, MIT.

## Install

Not on crates.io yet; depend on a tag:

```toml
[dependencies]
desktop-kit = { git = "https://github.com/AnisAbdellatif/desktop-kit", tag = "v0.6.0", features = ["capture", "session"] }
# with UI Automation and the SYSTEM-only parts:
# desktop-kit = { git = "...", tag = "v0.6.0", features = ["uac"] }
```

> 0.6.0: breaking — no capability is on by default; list the ones you use.

```rust
use desktop_kit::{capture, image, session};

if session::state() == session::SessionState::Locked {
    return Err(desktop_kit::Error::Locked);
}
let frame = capture::grab(capture::virtual_screen())?;
let png = image::encode_png(&image::downscale_box(&frame, 1280))?;
```

## Modules

| module | what | Windows | Linux (X11) | macOS |
| --- | --- | --- | --- | --- |
| `image` | RGBA `Frame`, PNG encode, box downscale, gray, change ratio, base64 (pure) | yes | yes | yes |
| `capture` | `grab(Rect)`, `virtual_screen()` | GDI `BitBlt` | X11 `GetImage` (not Wayland) | CoreGraphics, main display; `permitted()` (Screen Recording) |
| `display` | `list`, `set` (resolution, primary), `set_dpi_aware` | GDI | `xrandr` (first output is primary when none is marked) | main display only (pixels, scale from backing scale); `set` is `Unsupported` |
| `session` | `state()`, `input_desktop_name()`, `console_session_id()`, `current_session_id()`; Linux: `graphical()` (the active local login via `loginctl`, with its environment) and `Graphical::display_env()` (its display vars checked for root; Xauthority copied to `RUN_DIR`) | yes | `state()` (logind `LockedHint`), `graphical()` | `state()` is `Unknown` |
| `input` | `paste()` (Ctrl+V; macOS Cmd+V; Linux X11 only, via XTEST); Windows: `type_text`, `tap`; macOS: `trusted()`, `type_text`, `key("cmd-shift-4")`, `click(x, y, button, count)`, `scroll(x, y, clicks)` (pixels; needs Accessibility) | `SendInput` | XTEST (`paste` only) | CGEvent |
| `keyboard` | `foreground_hkl`, `layouts`, `set_layout`; Linux: `xkb()` (layout, variant from `_XKB_RULES_NAMES`) | yes | `xkb()` | no |
| `window` | `list`, `info`, `foreground`, `focus`, `act`, `process_name` | yes | EWMH (`hwnd` = X window id; not Wayland) | CoreGraphics list + Accessibility (`hwnd` = CGWindowID; main display; needs the Accessibility permission to focus / act, Screen Recording for titles) |
| `process` | `list` (pid, parent, name, command line, session, user, CPU time, memory, start), `kill` (optionally with children; 0 and pids above `i32::MAX` are `NotFound`), `cpu_percent` (pure) | yes | `/proc`, `SIGKILL` | libproc, `SIGKILL` (no command line or session) |
| `uia` | `Ui`, `tree`, `act` over UI Automation (Windows, COM) or AT-SPI (Linux, D-Bus via zbus) or AXUIElement (macOS); the tree shaping is pure | COM | AT-SPI | Accessibility API (needs the Accessibility permission) |
| `system` | `desktop`, `token`, `spawn`, `cmdline` | yes | `token` (an `Identity`: uid, gid, env; `Admin` is root with only the session's checked display vars and locale), `spawn` (as root or the session user, with its environment), `cmdline` | `cmdline` only |
| `system::uac` | find, inspect and answer the UAC consent prompt | yes | parsing only | parsing only |
| `clipboard` | text get/set, `concealed` (password-manager markers); Windows: `sequence()` (changes on every write) | retry on busy, concealed via registered formats | X11, concealed unchecked | NSPasteboard markers |

Coordinates are physical pixels; call `display::set_dpi_aware()` once at startup on Windows.

Errors are one enum, `desktop_kit::Error`: `Locked`, `NotFound`, `Unsupported`, `Os`. `Display`
prints the bare message, so `to_string()` is a ready user-facing string.

## Features

`default = []` (`error` and `image` are always compiled; every capability module is opt-in):

| feature | implies | adds |
| --- | --- | --- |
| `capture` | — | `capture` |
| `clipboard` | — | `clipboard`; pulls `arboard` |
| `display` | — | `display` |
| `input` | — | `input` |
| `keyboard` | — | `keyboard` |
| `process` | — | `process` |
| `session` | — | `session` |
| `window` | — | `window` |
| `uia` | `window` | `uia`; pulls `serde` (and `zbus` on Linux only) |
| `system` | `session`, `process` | `system::{desktop, token, spawn, cmdline}` |
| `uac` | `system`, `uia` | `system::uac` |

## Choosing features

Hazard tiers:
- **read-only**: `capture`, `display` (except `display::set`), `session`, `process` (except `process::kill`)
- **acts as the user**: `input`, `keyboard`, `window`, `clipboard`, `uia`
- **privilege**: `system`, `uac`, `process::kill`, `display::set`

Cargo unifies features across a workspace build, so another crate in the same workspace can turn on a feature a sensitive binary never asked for. Guard it at compile time with the `HAS_*` constants:

```rust
const _: () = assert!(!desktop_kit::HAS_SYSTEM);
```

## Security

`system` and `uac` only work when the process runs as SYSTEM in the target session
(SeTcbPrivilege, access to the input desktop and to other users' tokens); on Linux, as root
(`spawn` drops to the user with `initgroups`/`setgid`/`setuid`). They hand out the
user's elevated token without a prompt and can click "Yes" on UAC prompts. Never enable them in
a program that runs as the user, and put any program that does enable them behind
authentication. Credential prompts (UAC asking for a password) are detected: `allow` is refused, `deny` dismisses them; a password is never
filled in.

A program that forwards clipboard content anywhere must check `clipboard::concealed()` first and refuse when it is true.

## Status

Early. The API may change between 0.x tags. Windows and X11 code is exercised by its consumers on
real machines; the crate's own tests cover the pure parts only.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo hack clippy --each-feature --no-dev-deps -- -D warnings
cargo xwin clippy --target x86_64-pc-windows-msvc --all-features -- -D warnings  # also aarch64, no features
cargo clippy --target x86_64-unknown-linux-musl -- -D warnings                   # X11 code
```

The Windows code can be checked from macOS or Linux with
[`cargo-xwin`](https://github.com/rust-cross/cargo-xwin).

## License

MIT, see [LICENSE](LICENSE).
