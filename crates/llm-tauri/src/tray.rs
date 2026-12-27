//! System tray icon and menu for Lunar Light Music.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use llm_api::ApiCommand;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

use crate::state::TauriAppState;

const TRAY_ID: &str = "lunar-main-tray";

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn toggle_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let visible = w.is_visible().unwrap_or(false);
        let minimized = w.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = w.hide();
        } else {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
}

pub fn setup_tray(app: &tauri::AppHandle, state: Arc<TauriAppState>) -> tauri::Result<()> {
    let toggle_item =
        MenuItem::with_id(app, "tray_toggle_show", "表示 / 隠す", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let play_item = MenuItem::with_id(
        app,
        "tray_play_pause",
        "再生 / 一時停止",
        true,
        None::<&str>,
    )?;
    let next_item = MenuItem::with_id(app, "tray_next", "次の曲", true, None::<&str>)?;
    let prev_item = MenuItem::with_id(app, "tray_prev", "前の曲", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "終了", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &toggle_item,
            &sep1,
            &play_item,
            &next_item,
            &prev_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))
        .ok()
        .or_else(|| app.default_window_icon().cloned());

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Lunar Light Music")
        .show_menu_on_left_click(false);
    if let Some(img) = icon {
        builder = builder.icon(img);
    }

    let menu_state = Arc::clone(&state);
    builder
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "tray_toggle_show" => toggle_main_window(app),
            "tray_play_pause" => menu_state.handle_api_command(ApiCommand::TogglePlay),
            "tray_next" => menu_state.handle_api_command(ApiCommand::Next),
            "tray_prev" => {
                if menu_state.engine.snapshot().position_secs > 3.0 {
                    menu_state.seek_to(0.0);
                } else {
                    menu_state.handle_api_command(ApiCommand::Previous);
                }
            }
            "tray_quit" => {
                menu_state.allow_exit.store(true, Ordering::Release);
                menu_state.save_playback_state_now();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

pub fn set_tray_visible(
    app: &tauri::AppHandle,
    state: Arc<TauriAppState>,
    visible: bool,
) -> tauri::Result<()> {
    if visible {
        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            let _ = tray.set_visible(true);
        } else {
            setup_tray(app, state)?;
        }
    } else {
        if let Some(tray) = app.remove_tray_by_id(TRAY_ID) {
            let _ = tray.set_visible(false);
        }
        show_main_window(app);
    }
    Ok(())
}
