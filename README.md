# Sniripaste

**Pin a screenshot to your screen.** A [Snipaste](https://www.snipaste.com/)-style screen pinning tool for wlroots-style Wayland compositors — [Niri](https://github.com/niri-wm/niri) and [Hyprland](https://hypr.land/) / [Omarchy](https://omarchy.org/).

Press a hotkey, drag a region, and the captured pixels stay floating on top while you work.

![Alt text](sniripaste.png)

## Why

Reference a diagram while writing code. Compare two designs side-by-side. Keep an error message visible while you fix it. Pin the clipboard image without saving a file.

## Features

- **Region capture** — drag-to-select via `slurp`, pin the result.
- **Clipboard pin** — pin whatever image is on your clipboard.
- **Multi-pin** — as many floating windows as you want, each independently closeable.
- **Stays out of the way** — pins live in the compositor's floating layer, above your tiled windows.
- **Per-workspace** — a pin opens on the workspace you captured from and stays there, so each workspace keeps its own set of pins.
- **Keyboard actions on a focused pin** — copy to clipboard, save to disk, rotate, flip.
- **Zero-config daemon** — auto-spawns on first use, or run it as a systemd user service.

## Usage

```fish
sniripaste capture       # drag a region, get a pin
sniripaste clipboard     # pin the clipboard image
sniripaste list          # show every live pin
sniripaste close <id>    # close one pin
sniripaste close-all     # close every pin
```

### Keyboard shortcuts (focused pin window)

| Key       | Action                                  |
| --------- | --------------------------------------- |
| `Ctrl+C`  | Copy the pin's pixels to the clipboard  |
| `Ctrl+S`  | Save as PNG to the configured directory |
| `]` / `[` | Rotate 90° clockwise / counter-clockwise|
| `H` / `V` | Flip horizontal / vertical              |

Copy and save trigger a desktop notification via `notify-send`; rotate/flip
update the window in place. Edits stack — rotating then flipping operates on
the latest pixels, not the original capture.

### Configuration

Optional. Drop a TOML file at `~/.config/sniripaste/config.toml`:

```toml
save_dir = "~/Pictures/sniripaste"
filename_template = "sniripaste-{timestamp}.png"
```

Both fields are optional; missing fields fall back to the defaults shown.
The `{timestamp}` token expands to local time as `YYYYMMDD-HHMMSS`.

## Install

Requires Rust stable, a Wayland session on a compositor that implements
`zwlr_screencopy_v1`, and `slurp` + `wl-clipboard`. `libnotify` (for
`notify-send`) is optional but recommended — without it, copy/save still work
but produce no desktop toast.

### Build

```fish
cargo build --workspace --release
install -Dm755 target/release/sniripaste        ~/.local/bin/sniripaste
install -Dm755 target/release/sniripaste-daemon ~/.local/bin/sniripaste-daemon
```

### Wire it into Omarchy (Hyprland)

Omarchy already ships `slurp`, `wl-clipboard`, and `libnotify`; you only need
the Rust toolchain:

```fish
omarchy pkg add rust
```

Omarchy configures Hyprland in Lua, and user files load after Omarchy's
defaults — so drop the snippet in as its own module and require it last:

```fish
install -Dm644 contrib/omarchy/sniripaste.lua ~/.config/hypr/sniripaste.lua
echo 'require("hypr.sniripaste")' >> ~/.config/hypr/hyprland.lua
hyprctl reload; and hyprctl configerrors
```

The snippet floats every `sniripaste-pin` window, forces it opaque (Omarchy
renders all windows at `0.985 0.96` by default — a screenshot must not blend
with what's underneath), and binds capture to **Super+Shift+S**. That key ships
bound to the Google Maps web app, so the snippet unbinds it first; Google Maps
is still one `Super+Space` away.

See [`contrib/omarchy/sniripaste.lua`](contrib/omarchy/sniripaste.lua) for the
commented-out extras: clipboard and close-all binds, corner anchoring,
borderless pins, opening pins without stealing focus, and making pins follow
you across workspaces instead of staying put.

### Wire it into Niri

```fish
sudo pacman -S slurp wl-clipboard libnotify
```

Append [`contrib/niri/config-snippet.kdl`](contrib/niri/config-snippet.kdl) to
`~/.config/niri/config.kdl` — Niri reloads it automatically.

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

On Omarchy the equivalent is `o.launch_on_start("sniripaste-daemon")` in the
Lua snippet, which scopes the daemon under uwsm like everything else in the
session. Pick one, not both.

</details>

<details>
<summary><b>Environment variables</b></summary>

- `SNIRIPASTE_SOCKET` — override the daemon socket path.
- `SNIRIPASTE_SAVE_DIR` — write every capture to `<dir>/pin-<id>.png`.
- `SNIRIPASTE_SLURP_ARGS` — replace the default `slurp` argument list.
- `RUST_LOG` — daemon verbosity (default `info`).

</details>

## Status

MVP. Capture, clipboard pin, multi-window rendering, and IPC all work
end-to-end on Niri and on Hyprland (Omarchy). Nothing in the binaries is
compositor-specific — everything that is lives in `contrib/` — so it should
also work on any other wlroots compositor implementing `zwlr_screencopy_v1`.

**Not yet:** annotations, OCR, color picker, packaging.

**Known limitations:**
- Pins on scaled monitors render at physical-pixel size.
- Pins hide behind focused fullscreen windows — intentional in Niri's
  floating-layer design, and true of any plain floating window on Hyprland.
  On Hyprland you can trade this away: the `pin = true` rule keeps pins over
  fullscreen windows, but then they follow you across workspaces instead of
  staying on the one they were captured from.
- `sniripaste list` and `close-all` are global — they span every workspace,
  even though the pins themselves are per-workspace.

## License

MIT.
