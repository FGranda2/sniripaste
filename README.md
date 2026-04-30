# Sniripaste

**Pin a screenshot to your screen.** A [Snipaste](https://www.snipaste.com/)-style screen pinning tool for the [Niri](https://github.com/niri-wm/niri) Wayland compositor.

Press a hotkey, drag a region, and the captured pixels stay floating on top while you work.

![Alt text](sniripaste.png)

## Why

Reference a diagram while writing code. Compare two designs side-by-side. Keep an error message visible while you fix it. Pin the clipboard image without saving a file.

## Features

- **Region capture** — drag-to-select via `slurp`, pin the result.
- **Clipboard pin** — pin whatever image is on your clipboard.
- **Multi-pin** — as many floating windows as you want, each independently closeable.
- **Stays out of the way** — pins live in Niri's floating layer.
- **Zero-config daemon** — auto-spawns on first use, or run it as a systemd user service.

## Usage

```fish
sniripaste capture       # drag a region, get a pin
sniripaste clipboard     # pin the clipboard image
sniripaste list          # show every live pin
sniripaste close <id>    # close one pin
sniripaste close-all     # close every pin
```

## Install

Requires Rust stable, an active Niri session, and `slurp` + `wl-clipboard`.

```fish
sudo pacman -S slurp wl-clipboard
cargo build --workspace --release
install -Dm755 target/release/sniripaste        ~/.local/bin/sniripaste
install -Dm755 target/release/sniripaste-daemon ~/.local/bin/sniripaste-daemon
```

Append [`contrib/niri-config-snippet.kdl`](contrib/niri-config-snippet.kdl) to `~/.config/niri/config.kdl` — Niri reloads it automatically.

Press **Mod+Shift+S**, drag, and a pin appears.

<details>
<summary><b>Optional: run the daemon as a systemd user service</b></summary>

```fish
install -Dm644 contrib/sniripaste-daemon.service \
               ~/.config/systemd/user/sniripaste-daemon.service
pkill -f sniripaste-daemon; or true
systemctl --user daemon-reload
systemctl --user enable --now sniripaste-daemon.service
```

If the unit fails with `WAYLAND_DISPLAY is unset`, import the session env once:

```fish
systemctl --user import-environment WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP
systemctl --user restart sniripaste-daemon.service
```
Logs: `journalctl --user -f -u sniripaste-daemon.service`

</details>

<details>
<summary><b>Environment variables</b></summary>

- `SNIRIPASTE_SOCKET` — override the daemon socket path.
- `SNIRIPASTE_SAVE_DIR` — write every capture to `<dir>/pin-<id>.png`.
- `RUST_LOG` — daemon verbosity (default `info`).

</details>

## Status

MVP. Capture, clipboard pin, multi-window rendering, and IPC all work end-to-end on Niri. Should also work on any wlroots compositor implementing `zwlr_screencopy_v1`, though only Niri is tested.

**Not yet:** annotations, OCR, color picker, packaging.

**Known limitations:**
- Pins on scaled monitors render at physical-pixel size.
- Pins hide behind focused fullscreen windows — intentional in Niri's floating-layer design.

## License

MIT.
