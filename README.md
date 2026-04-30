# sniripaste

Snipaste-style screen pinning for the [Niri](https://github.com/YaLTeR/niri)
Wayland compositor.

Hotkey → drag a region → a floating window with the captured pixels
stays on screen while you work. Like a sticky note made from screen
pixels.

```
sniripaste capture           # drag a region, get a floating pin window
sniripaste clipboard         # pin the image currently on the clipboard
sniripaste list              # show every live pin
sniripaste close <id>        # close one pin
sniripaste close-all         # close every pin
```

## Status

Wayland-only, no X11 fallback. Targets Niri on CachyOS but should
work on any wlroots-based compositor that implements
`zwlr_screencopy_v1`.

Currently MVP: capture, clipboard pin, multi-window rendering, and
the IPC plumbing all work end-to-end. No annotations, OCR, or color
picker yet — see [docs/architecture.md](docs/architecture.md) for
the full out-of-scope list.

## Install (CachyOS / Arch + Niri)

User-local install into `~/.local/bin/`, with the daemon registered
as a systemd user service so it starts and stops with the Niri
session. Requires Rust stable (edition 2021) and an existing Niri
session.

```fish
# 1. Runtime dependencies.
sudo pacman -S slurp wl-clipboard

# 2. Build release artifacts.
cargo build --workspace --release

# 3. Install both binaries on PATH.
install -Dm755 target/release/sniripaste        ~/.local/bin/sniripaste
install -Dm755 target/release/sniripaste-daemon ~/.local/bin/sniripaste-daemon

# 4. Install the systemd user unit.
install -Dm644 contrib/sniripaste-daemon.service \
               ~/.config/systemd/user/sniripaste-daemon.service

# 5. If a daemon was already running (auto-spawned during development),
#    stop it so the systemd unit can bind the socket.
pkill -f sniripaste-daemon; or true

# 6. Enable & start the unit.
systemctl --user daemon-reload
systemctl --user enable --now sniripaste-daemon.service
systemctl --user status sniripaste-daemon.service   # expect: active (running)

# 7. Merge the Niri snippet into your config (manual edit — the file
#    is yours, and you may already have binds {} / window-rule {}).
$EDITOR ~/.config/niri/config.kdl
#    Append the contents of contrib/niri-config-snippet.kdl, then:
niri msg action reload-config

# 8. Verify.
sniripaste list                # → "no pins"
# Press Mod+Shift+S, drag a region — a floating pin window appears.
```

### Runtime knobs

- `SNIRIPASTE_SOCKET=/tmp/x.sock` — override the daemon socket path
  (also accepted by the CLI as `--socket`).
- `SNIRIPASTE_SAVE_DIR=/tmp/sniri-pins` — when set on the daemon,
  every successful capture is also written to
  `<dir>/pin-<id>.png`. Useful for verifying captures without
  opening the GUI; off by default.
- `RUST_LOG=debug` — daemon log verbosity (default `info`).

To override env for the systemd-managed daemon, drop a
`~/.config/systemd/user/sniripaste-daemon.service.d/override.conf`
with `[Service] Environment=...` and `systemctl --user daemon-reload
&& systemctl --user restart sniripaste-daemon`.

### Rebuild & reinstall

After `cargo build --release` produces a new artifact, the systemd
unit is still pointing at the previous copy in `~/.local/bin/`.
Repeat steps 3 and then:

```fish
systemctl --user restart sniripaste-daemon.service
```

### Uninstall

```fish
systemctl --user disable --now sniripaste-daemon.service
rm ~/.config/systemd/user/sniripaste-daemon.service
rm ~/.local/bin/sniripaste ~/.local/bin/sniripaste-daemon
# Then remove the sniripaste blocks from ~/.config/niri/config.kdl by hand
# and reload niri.
```

### Troubleshooting

- **Unit fails with "address already in use" / "another sniripaste-daemon
  is already listening"** — a manually-started daemon owns the socket.
  Run `pkill -f sniripaste-daemon` then `systemctl --user restart
  sniripaste-daemon`.
- **Daemon exits at startup, `WAYLAND_DISPLAY is unset`** — the user's
  systemd environment didn't import the Wayland session vars. From
  inside niri, run once:
  ```fish
  systemctl --user import-environment WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP
  systemctl --user restart sniripaste-daemon.service
  ```
  The cleanest long-term fix on niri is launching the session via
  [`uwsm`](https://github.com/Vladimir-csp/uwsm), which propagates
  the environment and activates `graphical-session.target`
  automatically.
- **Unit refuses to start ("the unit is configured to refuse manual
  start")** — your session isn't activating `graphical-session.target`.
  Start it once with `systemctl --user start graphical-session.target`,
  or change the unit's `WantedBy=` line to `default.target` (less
  clean — the daemon will start before Wayland is ready).
- **Inspect daemon logs:**
  ```fish
  journalctl --user -u sniripaste-daemon.service -f
  ```

### Without systemd

The CLI auto-spawns the daemon on first use if no socket is present
— the systemd unit is the recommended path but optional. Skip steps
4–6 above; the daemon will start on demand and survive the CLI exit
via `setsid(2)`.

## Limitations (MVP)

- Pins on **scaled monitors** appear at physical-pixel size and may
  look larger than the dragged region.
- Pins are **xdg-shell toplevels** in Niri's floating layer. They
  hide behind a focused fullscreen window on the same monitor — this
  is intentional in Niri's design and is the
  [Path A tradeoff documented in `docs/architecture.md`](docs/architecture.md).
- No annotation / OCR / color-picker / packaging yet.

## License

MIT OR Apache-2.0.
