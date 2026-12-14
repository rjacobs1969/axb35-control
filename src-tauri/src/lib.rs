//! AXB35 Control: power limits and fans of a Sixunited AXB35-02 board (Ryzen AI Max, Strix Halo).
//!
//! The window reads everything itself, without root ([`sensors`]). Changes go through the
//! privileged helper ([`privileged`]), whose own code checks them first ([`profiles`]). A tray
//! menu applies the saved profiles without opening the window.

mod privileged;
mod profiles;
mod sensors;

use profiles::{Applied, Config, Profile, Settings};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};

struct AppState {
    config: Mutex<Config>,
    path: PathBuf,
    roots: sensors::Roots,
}

#[derive(Serialize)]
struct StatusReply {
    #[serde(flatten)]
    status: sensors::Status,
    helper: privileged::HelperInfo,
    last_applied: Option<Applied>,
    limits_reset: bool,
}

#[derive(Clone, Serialize)]
struct AppliedEvent {
    name: String,
    ok: bool,
    message: String,
}

#[tauri::command]
fn status(state: State<AppState>) -> StatusReply {
    let status = sensors::read(&state.roots);
    let config = state.config.lock().expect("config lock");
    StatusReply {
        limits_reset: config.limits_reset(status.limits.as_ref()),
        last_applied: config.last_applied.clone(),
        helper: privileged::info(),
        status,
    }
}

#[tauri::command]
fn profiles(state: State<AppState>) -> Vec<Profile> {
    state.config.lock().expect("config lock").profiles.clone()
}

#[tauri::command]
fn save_profiles(app: AppHandle, state: State<AppState>, profiles: Vec<Profile>) -> Result<(), String> {
    Config::check_profiles(&profiles)?;
    let mut config = state.config.lock().expect("config lock");
    config.profiles = profiles;
    config.save(&state.path).map_err(|e| format!("{}: {e}", state.path.display()))?;
    let profiles = config.profiles.clone();
    drop(config);
    refresh_tray(&app, &profiles);
    Ok(())
}

#[tauri::command]
fn plan(settings: Settings) -> Result<Vec<String>, String> {
    privileged::plan(&settings)
}

#[tauri::command]
async fn apply(app: AppHandle, name: String, settings: Settings) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || apply_and_record(&app, &name, &settings))
        .await
        .map_err(|e| e.to_string())?
}

/// Applies settings, records them as the last applied (merged over the earlier ones), and tells
/// the window, which may not be the one that asked (the tray applies too).
fn apply_and_record(app: &AppHandle, name: &str, settings: &Settings) -> Result<String, String> {
    let result = privileged::apply(settings);
    if result.is_ok() && !privileged::dry_run() {
        let state = app.state::<AppState>();
        let mut config = state.config.lock().expect("config lock");
        let mut merged = config.last_applied.as_ref().map(|a| a.settings.clone()).unwrap_or_default();
        if settings.power_mode.is_some() {
            // The board may set its own limits with its mode: the earlier ones no longer hold.
            merged.power_mode = settings.power_mode.clone();
            merged.limits = None;
        }
        merged.limits = settings.limits.or(merged.limits);
        merged.cpu_fans = settings.cpu_fans.or(merged.cpu_fans);
        merged.system_fan = settings.system_fan.or(merged.system_fan);
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        config.last_applied = Some(Applied { name: name.to_owned(), settings: merged, at });
        if let Err(e) = config.save(&state.path) {
            eprintln!("axb35-control: could not save {}: {e}", state.path.display());
        }
    }
    let message = match &result {
        Ok(text) => text.clone(),
        Err(text) => text.clone(),
    };
    let _ = app.emit("applied", AppliedEvent { name: name.to_owned(), ok: result.is_ok(), message });
    result
}

fn tray_menu(app: &AppHandle, profiles: &[Profile]) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    for (index, profile) in profiles.iter().enumerate() {
        menu.append(&MenuItem::with_id(app, format!("profile:{index}"), &profile.name, true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "show", "Show window", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?)?;
    Ok(menu)
}

fn refresh_tray(app: &AppHandle, profiles: &[Profile]) {
    if let Some(tray) = app.tray_by_id("main") {
        match tray_menu(app, profiles) {
            Ok(menu) => {
                let _ = tray.set_menu(Some(menu));
            }
            Err(e) => eprintln!("axb35-control: tray menu: {e}"),
        }
    }
}

fn on_tray_menu(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    if id == "quit" {
        app.exit(0);
    } else if id == "show" {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    } else if let Some(index) = id.strip_prefix("profile:").and_then(|i| i.parse::<usize>().ok()) {
        let profile = app.state::<AppState>().config.lock().expect("config lock").profiles.get(index).cloned();
        if let Some(profile) = profile {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = apply_and_record(&app, &profile.name, &profile.settings) {
                    eprintln!("axb35-control: tray apply of '{}': {e}", profile.name);
                }
            });
        }
    }
}

pub fn run() {
    let path = profiles::config_path();
    let config = Config::load(&path);
    tauri::Builder::default()
        .manage(AppState { config: Mutex::new(config), path, roots: sensors::Roots::system() })
        .invoke_handler(tauri::generate_handler![status, profiles, save_profiles, plan, apply])
        .setup(|app| {
            let profiles = app.state::<AppState>().config.lock().expect("config lock").profiles.clone();
            let menu = tray_menu(app.handle(), &profiles)?;
            let mut tray = TrayIconBuilder::with_id("main").menu(&menu).tooltip("AXB35 Control").on_menu_event(on_tray_menu);
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            // Without a status-notifier host there is no tray; the window works all the same.
            if let Err(e) = tray.build(app) {
                eprintln!("axb35-control: no tray icon: {e}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("AXB35 Control failed to start");
}
