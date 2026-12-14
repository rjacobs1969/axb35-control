# AXB35 Control

A Tauri app for the power limits and fans of the Sixunited AXB35-02 board (Ryzen AI Max, Strix
Halo). `README.md` says what it does and how changes reach the hardware. `CLAUDE.md` is a symbolic
link to this file.

## Structure

```
helper/       axb35-helper: the only code that runs as root. No dependencies. lib.rs holds every
              check and the steps; main.rs runs them. The app links lib.rs for the same checks.
src-tauri/    The app: sensors.rs (readings, no root), profiles.rs (settings, profiles, config
              file), privileged.rs (pkexec), lib.rs (commands, tray).
src/          The window: Vue 3 + TypeScript. api.ts mirrors the Rust types.
packaging/    The polkit action and the menu entry.
scripts/      install-helper.sh (root part), install-app.sh (user part).
```

## Rules

- **The helper stays small and strict.** Anything it may write or run is a constant path or
  program; anything from the caller is a number in a range or a word from a closed list, checked
  before the first step. A new kind of change gets its checks and tests in `helper/src/lib.rs`
  first. Do not add dependencies to the helper.
- **Readings need no root.** Never read through the helper.
- **Nothing in development touches the hardware.** Run the app with `AXB35_DRY_RUN=1`; use
  `axb35-helper check`. Applying real limits or fan settings, or installing the helper or the
  polkit action, is the owner's call each time.
- English everywhere in the repository; the window is English only for now.
- Commit messages: conventional commits.

## Checks before a change is done

```bash
bun run typecheck
(cd helper && cargo test)
(cd src-tauri && cargo test)
bun run tauri build --no-bundle
```
