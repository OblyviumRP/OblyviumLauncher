use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const TRAY_ID: &str = "main";

pub fn show_launcher(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    let _ = app.remove_tray_by_id(TRAY_ID);
}

/// Esconde a janela e põe o ícone na bandeja (a 5.x faz isso quando o jogo abre com "esconder na bandeja").
#[tauri::command]
pub fn hide_to_tray(app: AppHandle) -> Result<(), String> {
    if app.tray_by_id(TRAY_ID).is_none() {
        let open = MenuItem::with_id(&app, "open", "Abrir o launcher", true, None::<&str>).map_err(|e| e.to_string())?;
        let quit = MenuItem::with_id(&app, "quit", "Sair", true, None::<&str>).map_err(|e| e.to_string())?;
        let menu = Menu::with_items(&app, &[&open, &quit]).map_err(|e| e.to_string())?;
        let icon = app.default_window_icon().cloned().ok_or("sem ícone do launcher")?;
        TrayIconBuilder::with_id(TRAY_ID)
            .icon(icon)
            .tooltip("Oblyvium Launcher")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "open" => show_launcher(app),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_launcher(tray.app_handle());
                }
            })
            .build(&app)
            .map_err(|e| e.to_string())?;
    }
    if let Some(w) = app.get_webview_window("main") {
        w.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn show_launcher_window(app: AppHandle) {
    show_launcher(&app);
}
