use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const TRAY_ID: &str = "main";

pub fn show_launcher(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        low_memory(&w, false);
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
            .tooltip(&app.package_info().name)
            .menu(&menu)
            .show_menu_on_left_click(false)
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
        low_memory(&w, true);
    }
    Ok(())
}

/// Escondido na bandeja (o jogo está aberto), o WebView2 descarta cache e devolve memória ao sistema.
#[cfg(windows)]
fn low_memory(w: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    let r = w.with_webview(move |wv| unsafe {
        let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        // WebView2 antigo (sem ICoreWebView2_19) só fica sem a economia.
        if let Ok(core) = wv.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    });
    if let Err(e) = r {
        eprintln!("[bandeja] memória do WebView2: {e}");
    }
}

#[cfg(not(windows))]
fn low_memory(_: &tauri::WebviewWindow, _: bool) {}

#[tauri::command]
pub fn show_launcher_window(app: AppHandle) {
    show_launcher(&app);
}
