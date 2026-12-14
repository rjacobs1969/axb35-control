# AXB35 Control

A Tauri app for the power limits and fans of the Sixunited AXB35-02 board (Ryzen AI Max, Strix
Halo). `README.md` says what it does and how changes reach the hardware. `CLAUDE.md` is a symbolic
link to this file.

## Structure

```
helper/       axb35-helper: the only code that runs as root. No dependencies. lib.rs holds every
              check and the steps; main.rs runs them. The app links lib.rs for the same checks.
core/         axb35-core, shared by the window and the MCP server: sensors.rs (readings, no
              root), profiles.rs (settings, profiles, config file), privileged.rs (pkexec),
              lib.rs (the status report, warnings).
src-tauri/    The window's backend: lib.rs (commands, tray; reads the config file again when
              the MCP server wrote it).
mcp/          axb35-mcp: the MCP server over stdio (JSON-RPC by hand, no SDK); --read-only.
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
- **The window and the MCP server stay alike.** Shared logic goes in `core/`, not in either of
  them. A change to what the window can apply gets its MCP tool (schema and description) too.
- **Nothing in development touches the hardware.** Run the app and the MCP server with
  `AXB35_DRY_RUN=1`; use `axb35-helper check`. The MCP tests run in dry run. Applying real
  limits or fan settings, or installing the helper or the polkit action, is the owner's call
  each time.
- English everywhere in the repository; the window is English only for now.
- Commit messages: conventional commits.

## Checks before a change is done

```bash
bun run typecheck
(cd helper && cargo test)
(cd core && cargo test)
(cd mcp && cargo test)
bun run tauri build --no-bundle
(cd mcp && cargo build --release)
```
