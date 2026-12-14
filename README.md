# AXB35 Control

A desktop app for the power limits and fans of mini PCs built on the Sixunited **AXB35-02** board
with an AMD Ryzen AI Max (Strix Halo): Bosgame M5, GMKtec EVO-X2, FEVM FA-EX9, Peladn YO1, NIMO AI
MiniPC, Corsair AI Workstation 300.

![AXB35 Control](docs/screenshot.png)

- **Live readings**, once a second: package power, the limits in effect and the power each one is
  measured against, CPU temperature and clocks, GPU clock, load and temperature, board temperature,
  and the three fans' speeds and modes.
- **Power**: the chip's sustained (STAPM and slow), fast and APU limits, from 25 to 120 W
  (fast up to 140 W), as `ryzenadj` sets them, with steps of 55, 70, 85, 100 and 120 W;
  the board's own power mode (quiet, balanced, performance).
- **Fans**: per group (the two CPU fans, the system fan), the board's own control, a fixed speed
  (0-100 % in steps of 20 %), or a curve run by the driver, with an editor and a chart.
- **Profiles** of all of these, applied from the window or from the tray menu. Built in: Quiet
  (55 W, board fans), Balanced (70 W, board fans), Gaming (85 W, gaming curve) and Performance
  (120 W, gaming curve).
- After a reboot or sleep, when the chip has forgotten the limits, the window says so and offers
  to apply the last ones again.
- An **MCP server** (`axb35-mcp`), so an AI assistant such as Claude can read the board and apply
  profiles, limits and fan settings through the same checks.

The fan card with the CPU fans on a curve (the line is the board temperature now, the dot the
fans' level):

![The fan card with a curve](docs/fans.png)

## What it needs

| Part | What for | Without it |
|---|---|---|
| [`ec_su_axb35`](https://github.com/cmetz/ec-su_axb35-linux) driver | fans, board temperature, power mode | those parts are empty |
| [`ryzen_smu`](https://github.com/amkillam/ryzen_smu) driver | reading the limits (its power table) | the limits are not shown |
| `ryzenadj` (`/usr/bin/ryzenadj`) | setting the limits | applying limits fails |
| polkit (`pkexec`) | running the helper as root | read-only |

Readings need no root: the app reads `/sys/class/ec_su_axb35`, hwmon (`k10temp`, `amdgpu`),
cpufreq and `/sys/kernel/ryzen_smu_drv/pm_table`, all readable by any user.

## Install

```bash
# 1. The privileged helper and its polkit action (needs your password once):
sudo scripts/install-helper.sh
# 2. The app, for you alone: ~/.local/bin/axb35-control and a menu entry:
scripts/install-app.sh
```

The fan driver, built by DKMS for every installed kernel and each new one, and loaded at boot
(the clone in `~/ec-su_axb35-linux` is only read; a copy installed earlier with `make install` is
replaced; the driver loaded now is left alone):

```bash
sudo scripts/install-ec-driver.sh [path/to/ec-su_axb35-linux]
```

`sudo scripts/install-helper.sh remove`, `scripts/install-app.sh remove` and
`sudo scripts/install-ec-driver.sh remove` undo them. Profiles and
the last applied settings are kept in `~/.config/axb35-control/config.json`.

## How changes are made

The window never writes to the hardware itself. It runs **`axb35-helper`** through `pkexec`:

```
pkexec /usr/local/libexec/axb35-control/axb35-helper set limits=85,85,100,85 fan1=curve:0,45,55,68,80/0,40,50,63,75
```

- The helper is a small Rust program without dependencies (`helper/`). It reads assignments,
  checks **all** of them before it changes anything, and then makes a fixed list of steps: writes
  to files under `/sys/class/ec_su_axb35` and one `/usr/bin/ryzenadj` call with a cleared
  environment. Paths and the program are constants; from the caller come only numbers and words
  from closed lists.
- Its checks: limits 25-120 W (fast 25-140 W), fast at least the sustained limits; fan levels
  0-5; curves of five temperatures 0-100 °C that do not fall, with each "down" lower than its "up"
  (or both 0) so the fans do not swing between levels, and full speed at 97 °C or lower.
- The app links the helper's code and runs the same checks while you edit, so the cards show why
  something would be refused and the exact steps before you apply (`What the helper will do`).
- The polkit action `local.axb35control.apply` lets the user of the active local session run it
  without a password (as a sudoers rule for `ryzenadj` would); anyone else
  needs an administrator's password.

`axb35-helper check ASSIGNMENT...` prints the steps without root and changes nothing.

### Order of the steps

The board's power mode is written first (the board may set its own limits with it), then the
limits, then the fans. A curve is written before its fan is switched to it, and a fan is switched
to fixed before its level is set.

## From a launcher, a shortcut or a stream deck

```bash
axb35-control --apply "Gaming"            # a saved profile, by name (case ignored), without a window
axb35-control --apply "Gaming" --notify   # the same, with a desktop notification of how it went
```

It goes through the same helper and checks as the window, and records the profile as the last
applied, so an open window shows it. The exit code is 0 when it applied, 1 when not, 2 for a wrong
command line. For a stream deck or a keyboard shortcut, a hidden launcher
(`~/.local/share/applications/axb35-gaming.desktop`) does it:

```ini
[Desktop Entry]
Type=Application
Name=AXB35: Gaming
Exec=/home/YOU/.local/bin/axb35-control --apply "Gaming" --notify
Icon=axb35-control
NoDisplay=true
```

## MCP server

`axb35-mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server over stdio, installed
with the app by `scripts/install-app.sh`. It reads the board as the window does and applies through the
same helper with the same checks. What it applies is recorded in the same config file, so the window
shows it.

| Tool | Changes something | What it does |
|---|---|---|
| `get_status` | no | readings, limits in effect, fans, power mode, last applied, whether the limits were reset |
| `list_profiles` | no | the saved profiles and which one is active |
| `check_settings` | no | the exact steps an apply would make, or why it would be refused, and warnings |
| `apply_profile` | yes | applies a saved profile by name |
| `apply_settings` | yes | applies limits, the board's power mode and/or fan settings; parts left out stay |

`axb35-mcp --read-only` offers only the first three. With `AXB35_DRY_RUN=1`, every apply lists its
steps and changes nothing.

Claude Code:

```bash
claude mcp add --scope user axb35-control -- ~/.local/bin/axb35-mcp
```

Claude Desktop and other clients (`mcpServers` in their JSON config):

```json
{
  "mcpServers": {
    "axb35-control": { "command": "/home/YOU/.local/bin/axb35-mcp", "args": [] }
  }
}
```

Most clients ask before each call of a tool that changes something; the apply tools are marked as such
(`readOnlyHint: false`).

## Things to know

- The limits last until a reboot and may be lost on sleep; the board's power mode may set its own.
- A fan curve is run by the driver, once a second, one level at a time. It lasts as long as the
  driver stays loaded.
- Measured on a Bosgame M5 (BIOS 1.07): the board's own fan control stops the fans below about 40 °C and lets the chip reach
  91-98 °C at 85 W. The app warns above 85 W when the CPU fans are on the board's control, and
  when both CPU fans stand still at 60 °C or more.

## Development

```bash
bun install
AXB35_DRY_RUN=1 bun run tauri dev   # applying only lists the steps
bun run typecheck
(cd helper && cargo test)           # the helper's checks
(cd core && cargo test)             # readings, profiles, plans, warnings
(cd mcp && cargo test)              # the MCP server
bun run tauri build --no-bundle     # src-tauri/target/release/axb35-control
(cd mcp && cargo build --release)   # mcp/target/release/axb35-mcp
```

Stack: Tauri 2 (Rust) with a Vue 3 + TypeScript window built by Vite; Bun for packages. The
readings, profiles and the helper call are in `core/`, shared by the window and the MCP server.

## License

GPL-3.0-or-later.
