#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod commands;
mod content;
mod crash;
mod instances;
mod msft;
mod play;
mod skins;
mod tray;
mod update;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

// Fase 0: medidor de fps, só em build de debug e com OBLYVIUM_FPS=1 no ambiente.
const FPS_PROBE: &str = include_str!("fps-probe.js");

/// Pasta do config.json. Até a Fase 7 o launcher em Tauri não usa a pasta da 5.x ("Oblyvium Launcher").
const WEBVIEW_DEPURACAO: &[&str] = &[
    "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
    "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
    "WEBVIEW2_USER_DATA_FOLDER",
    "WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
    "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    "WEBKIT_INSPECTOR_SERVER",
    "WEBKIT_INSPECTOR_HTTP_SERVER",
    "WEBKIT_INSPECTOR_PIPE",
];

fn launcher_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OBLYVIUM_CONFIG_DIR") {
        return dir.into();
    }
    dirs::config_dir().expect("pasta de configuração do sistema").join("Oblyvium Launcher Tauri")
}

fn main() {
    // A sonda do Vulkan roda neste mesmo executável, num processo à parte: um driver com defeito derruba só ela.
    if std::env::args().nth(1).as_deref() == Some(play::VULKAN_PROBE_ARG) {
        std::process::exit(play::vulkan_probe_exit_code());
    }
    if !cfg!(debug_assertions) {
        for var in WEBVIEW_DEPURACAO {
            std::env::remove_var(var);
        }
    }
    tauri::Builder::default()
        // Primeiro plugin: a segunda cópia só traz a janela da primeira para a frente.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| tray::show_launcher(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = launcher_dir();
            // Até a Fase 7 o launcher em Tauri não leva a config nem a pasta de dados da 5.x.
            // Pasta de dados padrão dentro da pasta do launcher de teste: até a Fase 7 nada vai para a da 5.x.
            let mut loaded = launcher_core::config::load(&dir, &dir, false)?;
            // Instalação nova começa no preset sugerido para o PC; quem já tinha config fica em Personalizado.
            if loaded.first_launch {
                let total = launcher_core::config::ram::total_memory();
                let suggested = launcher_core::config::preset::suggested(total);
                if loaded.config.set_performance_preset(suggested, total).is_ok() {
                    loaded.config.save()?;
                }
            }
            // O ouvinte do menu da bandeja é global e nunca sai: registrar uma vez só, não a cada hide_to_tray.
            app.on_menu_event(|app, e| match e.id().as_ref() {
                "open" => tray::show_launcher(app),
                "quit" => app.exit(0),
                _ => {}
            });
            let version = app.package_info().version.to_string();
            let modrinth = launcher_core::modrinth::Modrinth::new(&version).map_err(std::io::Error::other)?;
            let curseforge = launcher_core::curseforge::CurseForge::new(&version).map_err(std::io::Error::other)?;
            app.manage(commands::AppState {
                config: Mutex::new(loaded.config),
                first_launch: loaded.first_launch,
                launcher_dir: dir,
                distro: Mutex::new(None),
                feed: Mutex::new(Default::default()),
                changelog: launcher_core::feeds::changelog::Cache::new(),
                news: Default::default(),
                play: Default::default(),
                discord: launcher_core::discord::Discord::start(),
                modrinth,
                curseforge,
                meta: launcher_core::instances::meta::Meta::new().map_err(std::io::Error::other)?,
            });
            app.manage(content::ContentState::default());
            app.manage(update::UpdateState::default());
            update::log_opened(app.handle());

            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(app.package_info().name.clone())
                .inner_size(1100.0, 700.0)
                .min_inner_size(1100.0, 700.0)
                .decorations(false)
                .background_color(tauri::window::Color(6, 5, 9, 255));
            if cfg!(debug_assertions) && std::env::var_os("OBLYVIUM_FPS").is_some() {
                window = window.initialization_script(FPS_PROBE);
            }
            window.build()?;
            background::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::boot_snapshot,
            commands::set_launcher_setting,
            commands::set_game_setting,
            commands::set_language,
            commands::set_maximized,
            commands::open_data_folder,
            commands::load_distribution,
            skins::skin_profile,
            skins::upload_skin,
            skins::reset_skin,
            skins::set_cape,
            skins::skin_library,
            skins::add_skin_from_file,
            skins::add_skin_from_current,
            skins::rename_library_skin,
            skins::remove_library_skin,
            skins::apply_library_skin,
            commands::select_server,
            commands::select_profile,
            commands::update_profile,
            commands::remove_profile,
            commands::set_pack_mod_enabled,
            commands::select_account,
            commands::validate_selected_account,
            commands::login_offline,
            commands::login_microsoft,
            commands::logout,
            commands::server_status,
            commands::site_status,
            commands::help_link,
            commands::load_news,
            commands::poll_feed,
            commands::mark_feed_seen,
            commands::load_changelog,
            commands::open_external,
            crash::prepare_crash_report,
            crash::prepare_launch_failure_report,
            crash::pending_crash_report,
            crash::dismiss_crash_report,
            crash::send_crash_report,
            crash::prepare_log_report,
            play::play,
            play::verify_files,
            background::prefetch_now,
            background::missing_download,
            play::answer_java,
            play::stop_game,
            play::open_games,
            play::preparing_target,
            play::reattach_game,
            play::memory_warning,
            play::vulkan_problem,
            content::list_content,
            content::set_content_enabled,
            content::remove_content,
            content::update_content,
            content::open_content_folder,
            content::open_game_folder,
            content::screenshots,
            content::latest_log,
            content::share_log,
            content::upload_content,
            content::add_content_files,
            content::show_file,
            content::content_categories,
            content::content_search,
            content::content_project,
            content::content_install,
            content::export_additions,
            content::pick_additions,
            content::describe_additions,
            content::import_additions,
            instances::reload_instances,
            instances::game_versions,
            instances::supported_versions,
            instances::loader_versions,
            instances::create_instance,
            instances::pick_image,
            instances::import_mrpack,
            instances::install_modpack,
            instances::modpack_versions,
            instances::instance_versions,
            instances::switch_modpack,
            instances::revert_modpack,
            instances::modpack_missing,
            instances::take_downloads,
            instances::cancel_modpack,
            instances::pending_modpacks,
            instances::export_mrpack,
            instances::update_instance,
            instances::set_instance_icon,
            instances::clear_instance_icon,
            instances::duplicate_instance,
            instances::remove_instance,
            instances::worlds,
            instances::remove_world,
            instances::list_files,
            instances::open_instance_path,
            update::check_update,
            update::check_update_now,
            update::download_update,
            update::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao abrir o launcher")
        .run(|_app, _event| {
            // macOS: clicar no ícone do Dock com o launcher escondido traz a janela de volta.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                tray::show_launcher(_app);
            }
        });
}

#[cfg(test)]
mod tests {
    const FONTES: &[(&str, &str)] = &[
        ("commands.rs", include_str!("commands.rs")),
        ("content.rs", include_str!("content.rs")),
        ("crash.rs", include_str!("crash.rs")),
        ("instances.rs", include_str!("instances.rs")),
        ("msft.rs", include_str!("msft.rs")),
        ("play.rs", include_str!("play.rs")),
        ("skins.rs", include_str!("skins.rs")),
        ("update.rs", include_str!("update.rs")),
    ];
    const PROIBIDOS: &[&str] = &["ticket", "Ticket", "Saved", "vac", "prove", "Prove", "key", "Key", "[u8; 32]"];

    #[test]
    fn nenhum_comando_devolve_ticket_chave_ou_prova() {
        let mut comandos = 0;
        for (nome, fonte) in FONTES {
            for (i, _) in fonte.match_indices("#[tauri::command]") {
                let assinatura = &fonte[i..i + fonte[i..].find('{').expect("corpo do comando")];
                let retorno = assinatura.split_once("->").map(|(_, r)| r).unwrap_or("");
                for p in PROIBIDOS {
                    assert!(!retorno.contains(p), "{nome}: comando devolve {p}: {assinatura}");
                }
                comandos += 1;
            }
        }
        assert!(comandos > 40, "achei só {comandos} comandos; faltou um arquivo em FONTES");
    }

    #[test]
    fn eventos_do_jogo_sem_ticket_chave_ou_prova() {
        let play = include_str!("play.rs");
        let inicio = play.find("pub enum PlayEvent").expect("PlayEvent");
        let corpo = &play[inicio..inicio + play[inicio..].find("\n}").expect("fim do PlayEvent")];
        for p in PROIBIDOS {
            assert!(!corpo.contains(p), "PlayEvent leva {p}");
        }
    }
}

