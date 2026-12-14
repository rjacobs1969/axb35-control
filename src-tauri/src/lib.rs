//! AXB35 Control: power limits and fans of a Sixunited AXB35-02 board (Ryzen AI Max, Strix Halo).
//!
//! The readings, settings and the helper call are in `axb35-core`, shared with the MCP server. This
//! crate is the window's side: its commands, and a tray menu that applies the saved profiles.
//! The config file may also change under the window (the MCP server applies and records too); the
//! window reads it again when it does.

pub mod cli;

use axb35_core::profiles::{Config, Profile, Settings};
use axb35_core::{Report, privileged, sensors};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};

struct Loaded {
    config: Config,
    /// The config file's change time when it was last read or written here.
    modified: Option<SystemTime>,
}

struct AppState {
    loaded: Mutex<Loaded>,
    path: PathBuf,
    roots: sensors::Roots,
}

#[derive(Clone, Serialize)]
struct AppliedEvent {
    name: String,
    ok: bool,
    message: String,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reads the config file again if something else wrote it; tells the window when the profiles
/// changed.
fn reload_if_changed(app: &AppHandle, state: &AppState) {
    let now = modified(&state.path);
    let mut loaded = state.loaded.lock().expect("config lock");
    if now.is_none() || now == loaded.modified {
        return;
    }
    let config = Config::load(&state.path);
    let profiles_changed = config.profiles != loaded.config.profiles;
    *loaded = Loaded { config, modified: now };
    if profiles_changed {
        let profiles = loaded.config.profiles.clone();
        drop(loaded);
        refresh_tray(app, &profiles);
        let _ = app.emit("profiles-changed", ());
    }
}

fn save(state: &AppState, loaded: &mut Loaded) -> Result<(), String> {
    loaded.config.save(&state.path).map_err(|e| format!("{}: {e}", state.path.display()))?;
    loaded.modified = modified(&state.path);
    Ok(())
}

#[tauri::command]
fn status(app: AppHandle, state: State<AppState>) -> Report {
    reload_if_changed(&app, &state);
    let loaded = state.loaded.lock().expect("config lock");
    axb35_core::report(&state.roots, &loaded.config)
}

#[tauri::command]
fn profiles(state: State<AppState>) -> Vec<Profile> {
    state.loaded.lock().expect("config lock").config.profiles.clone()
}

#[tauri::command]
fn save_profiles(app: AppHandle, state: State<AppState>, profiles: Vec<Profile>) -> Result<(), String> {
    Config::check_profiles(&profiles)?;
    let mut loaded = state.loaded.lock().expect("config lock");
    loaded.config.profiles = profiles;
    save(&state, &mut loaded)?;
    let profiles = loaded.config.profiles.clone();
    drop(loaded);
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

/// Applies settings, records them as the last applied, and tells the window, which may not be the
/// one that asked (the tray applies too).
fn apply_and_record(app: &AppHandle, name: &str, settings: &Settings) -> Result<String, String> {
    let result = privileged::apply(settings);
    if result.is_ok() && !privileged::dry_run() {
        let state = app.state::<AppState>();
        reload_if_changed(app, &state);
        let mut loaded = state.loaded.lock().expect("config lock");
        loaded.config.record(name, settings, axb35_core::now());
        if let Err(e) = save(&state, &mut loaded) {
            eprintln!("axb35-control: could not save: {e}");
        }
    }
    let message = match &result {
        Ok(text) | Err(text) => text.clone(),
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
        let profile = app.state::<AppState>().loaded.lock().expect("config lock").config.profiles.get(index).cloned();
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
    let path = axb35_core::profiles::config_path();
    let loaded = Loaded { config: Config::load(&path), modified: modified(&path) };
    tauri::Builder::default()
        .manage(AppState { loaded: Mutex::new(loaded), path, roots: sensors::Roots::system() })
        .invoke_handler(tauri::generate_handler![status, profiles, save_profiles, plan, apply])
        .setup(|app| {
            let profiles = app.state::<AppState>().loaded.lock().expect("config lock").config.profiles.clone();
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
