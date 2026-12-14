//! `axb35-mcp`: a Model Context Protocol server for AXB35 Control, over stdio.
//!
//! ```text
//! axb35-mcp               every tool
//! axb35-mcp --read-only   only the tools that change nothing: get_status, list_profiles, check_settings
//! ```
//!
//! It reads the board as the window does (no root) and applies through the same helper, with the
//! same checks. It records what it applied in the same config file, so the window shows it too.
//! `AXB35_DRY_RUN=1` makes every apply list its steps and change nothing.
//!
//! Messages are JSON-RPC 2.0, one per line, on stdin and stdout; anything else goes to stderr.

use axb35_core::profiles::{Config, Settings};
use axb35_core::{privileged, sensors};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// The protocol versions this server speaks, newest first. It answers with the client's version
/// when it is one of these, otherwise with the newest.
const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Power limits and fans of a mini PC on the Sixunited AXB35-02 board (AMD Ryzen AI Max, Strix Halo). \
The power limit is shared by CPU and GPU. Read the board with get_status before changing anything, use check_settings to see \
what a change would do, and prefer a saved profile (list_profiles, apply_profile). Limits are lost on a reboot and may be \
on sleep (get_status: limits_reset). Above 85 W the CPU fans should be on a curve.";

const SETTINGS_KEYS: [&str; 4] = ["limits", "power_mode", "cpu_fans", "system_fan"];

const USAGE: &str = "usage: axb35-mcp [--read-only]   (an MCP server on stdin/stdout; AXB35_DRY_RUN=1 changes nothing)";

struct Server {
    roots: sensors::Roots,
    config_path: PathBuf,
    read_only: bool,
    dry_run: bool,
}

/// A JSON-RPC error: code and message.
type Failure = (i64, String);

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A tool's result: the JSON as text for any client, and as structured content.
fn success(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_default();
    json!({ "content": [{ "type": "text", "text": text }], "structuredContent": value, "isError": false })
}

/// A tool that ran but could not do what was asked: the model sees why.
fn failure(message: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": message.into() }], "isError": true })
}

fn tool(name: &str, title: &str, description: &str, input: Value, read_only: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": input,
        "annotations": {
            "title": title,
            "readOnlyHint": read_only,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false
        }
    })
}

fn settings_schema() -> Value {
    let watts = |low: u32, high: u32, what: &str| json!({ "type": "integer", "minimum": low, "maximum": high, "description": what });
    let temps = json!({ "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 100 }, "minItems": 5, "maxItems": 5 });
    let fan = |which: &str| {
        json!({
            "description": format!(
                "{which}. auto: the board's own control (it stops the fans below about 40 °C). fixed: one speed, level 0-5 \
                 (0, 20, 40, 60, 80, 100 %). curve: run by the driver once a second, one level at a time: up to level i when \
                 the board temperature is at least up[i-1] °C, down from level i at down[i-1] °C or lower; each down lower \
                 than its up (or both 0, which keeps the fans from stopping), neither list falling, up[4] at most 97. \
                 The gaming curve: up [0,45,55,68,80], down [0,40,50,63,75]."
            ),
            "oneOf": [
                { "type": "object", "properties": { "kind": { "const": "auto" } }, "required": ["kind"], "additionalProperties": false },
                { "type": "object", "properties": { "kind": { "const": "fixed" }, "level": { "type": "integer", "minimum": 0, "maximum": 5 } },
                  "required": ["kind", "level"], "additionalProperties": false },
                { "type": "object", "properties": { "kind": { "const": "curve" }, "up": temps, "down": temps },
                  "required": ["kind", "up", "down"], "additionalProperties": false }
            ]
        })
    };
    json!({
        "type": "object",
        "description": "Give one or more parts; parts left out stay as they are.",
        "properties": {
            "limits": {
                "type": "object",
                "description": "Power limits in whole watts. Usual steps (stapm/slow/fast/apu): 55/55/100/70, 70/70/100/70, 85/85/100/85, 100/100/120/100, 120/120/140/120.",
                "properties": {
                    "stapm": watts(25, 120, "sustained (STAPM) limit"),
                    "slow": watts(25, 120, "slow PPT limit, normally the same as stapm"),
                    "fast": watts(25, 140, "fast PPT limit for bursts of a few seconds; at least stapm and slow"),
                    "apu": watts(25, 120, "APU slow limit")
                },
                "required": ["stapm", "slow", "fast", "apu"],
                "additionalProperties": false
            },
            "power_mode": {
                "type": "string",
                "enum": ["quiet", "balanced", "performance"],
                "description": "The board's own power mode. Written before the limits, since the board may set its own limits with it."
            },
            "cpu_fans": fan("Fans 1 and 2, which cool the chip"),
            "system_fan": fan("Fan 3, the system fan")
        },
        "additionalProperties": false
    })
}

/// Settings from a tool's arguments, refusing keys it does not know (a misspelt key would
/// otherwise be left out without a word).
fn settings_from(args: &Value) -> Result<Settings, String> {
    if let Some(unknown) = args.as_object().into_iter().flat_map(|o| o.keys()).find(|k| !SETTINGS_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown setting '{unknown}' (limits, power_mode, cpu_fans, system_fan)"));
    }
    let settings: Settings = serde_json::from_value(args.clone()).map_err(|e| format!("the settings do not read: {e}"))?;
    if settings.to_args().is_empty() {
        return Err("nothing to change: give limits, power_mode, cpu_fans or system_fan".into());
    }
    Ok(settings)
}

impl Server {
    fn config(&self) -> Config {
        Config::load(&self.config_path)
    }

    /// One line from the client; `None` when nothing is to be answered (a notification).
    fn handle_line(&self, line: &str) -> Option<String> {
        match serde_json::from_str::<Value>(line) {
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}")).to_string()),
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then(|| Value::Array(replies).to_string())
            }
            Ok(message) => self.handle(&message).map(|v| v.to_string()),
        }
    }

    fn handle(&self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response from the client (this server asks nothing), or no request at all.
            let is_response = message.get("result").is_some() || message.get("error").is_some();
            return (!is_response).then(|| error(id.unwrap_or(Value::Null), -32600, "invalid request: no method"));
        };
        let id = id?; // Notifications get no answer.
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        Some(match method {
            "initialize" => ok(id, self.initialize(&params)),
            "ping" => ok(id, json!({})),
            "tools/list" => ok(id, json!({ "tools": self.tools() })),
            "tools/call" => match self.call(&params) {
                Ok(result) => ok(id, result),
                Err((code, text)) => error(id, code, &text),
            },
            _ => error(id, -32601, &format!("method not found: {method}")),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
        let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "axb35-control", "title": "AXB35 Control", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS
        })
    }

    fn tools(&self) -> Vec<Value> {
        let none = json!({ "type": "object", "properties": {}, "additionalProperties": false });
        let mut tools = vec![
            tool(
                "get_status",
                "Board status",
                "Readings now: package power (W), the power limits in effect and the power measured against each, CPU \
                 temperature (Tctl) and clocks, GPU clock, load and temperature, board temperature, the three fans' speed, \
                 mode, level and curve, the board's power mode, what was applied last, and limits_reset (true when a reboot \
                 or sleep has reset the limits applied last).",
                none.clone(),
                true,
            ),
            tool(
                "list_profiles",
                "Saved profiles",
                "The saved profiles (built in: Quiet 55 W board fans, Balanced 70 W board fans, Gaming 85 W gaming curve, \
                 Performance 120 W gaming curve, plus any the user saved) with their settings, and which one is active.",
                none,
                true,
            ),
            tool(
                "check_settings",
                "Check settings",
                "Checks settings as apply_settings would and returns the exact steps the helper would make, or why it \
                 would refuse them, plus warnings. Changes nothing.",
                settings_schema(),
                true,
            ),
        ];
        if !self.read_only {
            tools.push(tool(
                "apply_profile",
                "Apply a profile",
                "Applies a saved profile by name (case ignored): its power limits and fan settings. Returns the helper's \
                 report, warnings, and the limits and fans after it.",
                json!({
                    "type": "object",
                    "properties": { "name": { "type": "string", "description": "The profile's name, as list_profiles gives it" } },
                    "required": ["name"],
                    "additionalProperties": false
                }),
                false,
            ));
            tools.push(tool(
                "apply_settings",
                "Apply settings",
                "Applies power limits, the board's power mode and/or fan settings; parts left out stay as they are. \
                 Every value is checked first (limits 25-120 W, fast up to 140 W; checked fan curves); nothing changes \
                 when one is refused. Returns the helper's report, warnings, and the limits and fans after it.",
                settings_schema(),
                false,
            ));
        }
        tools
    }

    fn call(&self, params: &Value) -> Result<Value, Failure> {
        let name = params.get("name").and_then(Value::as_str).ok_or((-32602, "tools/call needs a tool name".to_string()))?;
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return Err((-32602, "the arguments must be an object".into()));
        }
        let changes = matches!(name, "apply_profile" | "apply_settings");
        if changes && self.read_only {
            return Err((-32602, format!("unknown tool: {name} (this server runs with --read-only)")));
        }
        Ok(match name {
            "get_status" => success(json!(axb35_core::report(&self.roots, &self.config()))),
            "list_profiles" => {
                let config = self.config();
                let report = axb35_core::report(&self.roots, &config);
                let active = report.last_applied.as_ref().filter(|_| !report.limits_reset).map(|a| a.name.clone());
                let profiles: Vec<Value> = config
                    .profiles
                    .iter()
                    .map(|p| json!({ "name": p.name, "active": active.as_deref() == Some(p.name.as_str()), "settings": p.settings }))
                    .collect();
                success(json!({ "profiles": profiles, "last_applied": report.last_applied }))
            }
            "check_settings" => match settings_from(&args).and_then(|s| privileged::plan(&s).map(|steps| (s, steps))) {
                Ok((settings, steps)) => {
                    let report = axb35_core::report(&self.roots, &self.config());
                    success(json!({ "steps": steps, "warnings": axb35_core::warnings(&report, &settings) }))
                }
                Err(e) => failure(e),
            },
            "apply_settings" => match settings_from(&args) {
                Ok(settings) => self.apply("Custom (MCP)", &settings),
                Err(e) => failure(e),
            },
            "apply_profile" => {
                let wanted = args.get("name").and_then(Value::as_str).unwrap_or_default();
                let config = self.config();
                match config.profile(wanted) {
                    Some(profile) => self.apply(&profile.name, &profile.settings),
                    None => {
                        let names: Vec<&str> = config.profiles.iter().map(|p| p.name.as_str()).collect();
                        failure(format!("no profile called '{wanted}'; the profiles are: {}", names.join(", ")))
                    }
                }
            }
            _ => return Err((-32602, format!("unknown tool: {name}"))),
        })
    }

    fn apply(&self, name: &str, settings: &Settings) -> Value {
        let before = axb35_core::report(&self.roots, &self.config());
        let mut warnings = axb35_core::warnings(&before, settings);
        let output = match privileged::apply_with(settings, self.dry_run) {
            Ok(output) => output,
            Err(e) => return failure(e),
        };
        if !self.dry_run {
            let mut config = self.config();
            config.record(name, settings, axb35_core::now());
            if let Err(e) = config.save(&self.config_path) {
                warnings.push(format!("applied, but not recorded in {}: {e}", self.config_path.display()));
            }
        }
        let after = axb35_core::report(&self.roots, &self.config());
        success(json!({
            "applied": name,
            "dry_run": self.dry_run,
            "helper": output,
            "warnings": warnings,
            "limits_in_effect": after.status.limits,
            "power_mode": after.status.ec.as_ref().and_then(|ec| ec.power_mode.clone()),
            "fans": after.status.ec.map(|ec| ec.fans)
        }))
    }
}

fn main() {
    let mut read_only = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--read-only" => read_only = true,
            "--version" => {
                println!("axb35-mcp {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(if arg == "--help" || arg == "-h" { 0 } else { 2 });
            }
        }
    }
    let server = Server {
        roots: sensors::Roots::system(),
        config_path: axb35_core::profiles::config_path(),
        read_only,
        dry_run: privileged::dry_run(),
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line) {
            if writeln!(stdout, "{reply}").and_then(|()| stdout.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture {
        server: Server,
        dir: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// A server over a made-up board (fans on the board's control at 50 °C), in dry run.
    fn fixture(read_only: bool) -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("axb35-mcp-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let put = |path: &str, text: &str| {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        put("ec/temp1/temp", "50\n");
        put("ec/apu/power_mode", "balanced\n");
        for id in 1..=3 {
            put(&format!("ec/fan{id}/mode"), "auto\n");
            put(&format!("ec/fan{id}/rpm"), "1500\n");
        }
        let roots = sensors::Roots { ec: dir.join("ec"), hwmon: dir.join("hwmon"), cpu: dir.join("cpu"), smu: dir.join("smu") };
        let server = Server { roots, config_path: dir.join("config.json"), read_only, dry_run: true };
        Fixture { server, dir }
    }

    fn ask(server: &Server, message: Value) -> Value {
        serde_json::from_str(&server.handle_line(&message.to_string()).expect("an answer")).unwrap()
    }

    fn call(server: &Server, name: &str, arguments: Value) -> Value {
        let reply = ask(server, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        reply["result"].clone()
    }

    #[test]
    fn initialize_answers_with_the_clients_version_when_known() {
        let f = fixture(false);
        let reply = ask(&f.server, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }));
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(reply["result"]["serverInfo"]["name"], "axb35-control");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        let reply = ask(&f.server, json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }));
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(f.server.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    }

    #[test]
    fn read_only_leaves_out_and_refuses_the_tools_that_change_things() {
        let all = fixture(false);
        let names = |server: &Server| -> Vec<String> {
            ask(server, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names(&all.server), ["get_status", "list_profiles", "check_settings", "apply_profile", "apply_settings"]);
        let read_only = fixture(true);
        assert_eq!(names(&read_only.server), ["get_status", "list_profiles", "check_settings"]);
        let reply = ask(&read_only.server, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "apply_profile", "arguments": { "name": "Quiet" } } }));
        assert_eq!(reply["error"]["code"], -32602);
    }

    #[test]
    fn status_and_profiles_read_the_board_and_the_config() {
        let f = fixture(false);
        let status = call(&f.server, "get_status", json!({}));
        assert_eq!(status["isError"], false);
        assert_eq!(status["structuredContent"]["ec"]["temp_c"], 50.0);
        assert_eq!(status["structuredContent"]["ec"]["fans"][2]["label"], "System fan");
        let profiles = call(&f.server, "list_profiles", json!({}));
        assert_eq!(profiles["structuredContent"]["profiles"][2]["name"], "Gaming");
        assert_eq!(profiles["structuredContent"]["profiles"][2]["active"], false);
    }

    #[test]
    fn check_settings_gives_the_steps_or_says_why_not() {
        let f = fixture(false);
        let checked = call(&f.server, "check_settings", json!({ "limits": { "stapm": 100, "slow": 100, "fast": 120, "apu": 100 } }));
        assert_eq!(checked["isError"], false);
        assert_eq!(checked["structuredContent"]["steps"][0], "run /usr/bin/ryzenadj --stapm-limit=100000 --slow-limit=100000 --apu-slow-limit=100000 --fast-limit=120000");
        // Fans on the board's control at above 85 W.
        assert_eq!(checked["structuredContent"]["warnings"].as_array().unwrap().len(), 1);

        for wrong in [
            json!({ "limits": { "stapm": 85, "slow": 85, "fast": 80, "apu": 85 } }),
            json!({ "limit": { "stapm": 85, "slow": 85, "fast": 100, "apu": 85 } }),
            json!({ "cpu_fans": { "kind": "curve", "up": [0, 45, 55, 68, 80], "down": [0, 45, 50, 63, 75] } }),
            json!({ "power_mode": "turbo" }),
            json!({}),
        ] {
            let reply = call(&f.server, "check_settings", wrong.clone());
            assert_eq!(reply["isError"], true, "{wrong}");
        }
    }

    #[test]
    fn applying_in_dry_run_lists_the_steps_and_records_nothing() {
        let f = fixture(false);
        let applied = call(&f.server, "apply_profile", json!({ "name": "gaming" }));
        assert_eq!(applied["isError"], false);
        assert_eq!(applied["structuredContent"]["applied"], "Gaming");
        assert!(applied["structuredContent"]["helper"].as_str().unwrap().starts_with("Dry run"));
        assert!(!f.server.config_path.exists());

        let settings = call(&f.server, "apply_settings", json!({ "cpu_fans": { "kind": "fixed", "level": 0 } }));
        assert_eq!(settings["structuredContent"]["warnings"].as_array().unwrap().len(), 1);
        let missing = call(&f.server, "apply_profile", json!({ "name": "Turbo" }));
        assert_eq!(missing["isError"], true);
        assert!(missing["content"][0]["text"].as_str().unwrap().contains("Quiet"));
    }

    #[test]
    fn protocol_errors_answer_as_json_rpc_says() {
        let f = fixture(false);
        let reply: Value = serde_json::from_str(&f.server.handle_line("{ not json").unwrap()).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
        assert_eq!(ask(&f.server, json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }))["error"]["code"], -32601);
        assert_eq!(ask(&f.server, json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "format_disk" } }))["error"]["code"], -32602);
        assert_eq!(ask(&f.server, json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }))["result"], json!({}));
        // A client's answer to a request of ours (none are sent) is not answered.
        assert!(f.server.handle_line(r#"{"jsonrpc":"2.0","id":9,"result":{}}"#).is_none());
        let batch: Value = serde_json::from_str(
            &f.server
                .handle_line(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/initialized"}]"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(batch.as_array().unwrap().len(), 1);
    }
}
