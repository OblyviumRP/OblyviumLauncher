use crate::msft;
use launcher_core::auth::{self, microsoft};
use launcher_core::config::accounts::{AccountInfo, AccountsView};
use launcher_core::distro::view::strip_tags;
use std::time::{SystemTime, UNIX_EPOCH};
use launcher_core::config::settings::{GameSettings, LauncherSettings};
use launcher_core::config::{profiles, ram, Config};
use launcher_core::distro::view::{self, DistroView};
use launcher_core::distro::{fetch, sync, Distribution};
use launcher_core::feeds::{self, changelog, news, notifications};
use launcher_core::instances::{self, store};
use launcher_core::status;
use std::collections::HashSet;
use std::time::Instant;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub config: Mutex<Config>,
    pub first_launch: bool,
    /// Pasta do config.json; a cópia local da distribuição fica nela também.
    pub launcher_dir: PathBuf,
    /// Última distribuição carregada; `None` até o boot.
    pub distro: Mutex<Option<Arc<Distribution>>>,
    /// Feed de notificações entre uma leitura e outra (electron.ts: feedCache, feedEtag, feedClock).
    pub feed: Mutex<FeedState>,
    pub changelog: changelog::Cache,
    pub news: news::Cache,
    /// Uma abertura por vez, o jogo rodando e a pergunta do Java (`busy`/`running` do launchservice).
    pub play: crate::play::PlayState,
    pub discord: launcher_core::discord::Discord,
    /// Clientes da Modrinth e do CurseForge, com os caches da sessão (hashes, projetos, categorias).
    pub modrinth: launcher_core::modrinth::Modrinth,
    pub curseforge: launcher_core::curseforge::CurseForge,
    /// Versões do Minecraft e dos loaders para os modpacks dos jogadores.
    pub meta: instances::meta::Meta,
}

/// Tudo que a interface lê de forma síncrona, entregue de uma vez no início.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    app_version: String,
    first_launch: bool,
    launcher_settings: LauncherSettings,
    game_settings: GameSettings,
    language: Option<String>,
    maximized: bool,
    accounts: AccountsView,
}

pub(crate) fn lock(state: &AppState) -> MutexGuard<'_, Config> {
    state.config.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Muda uma cópia e só troca o estado depois de gravar: uma falha na gravação não deixa memória e disco diferentes.
pub(crate) fn update(
    state: &AppState,
    change: impl FnOnce(&mut Config) -> Result<(), String>,
) -> Result<MutexGuard<'_, Config>, String> {
    let mut c = lock(state);
    let mut next = c.clone();
    change(&mut next)?;
    next.save().map_err(|e| format!("não foi possível gravar a config: {e}"))?;
    *c = next;
    Ok(c)
}

pub(crate) fn distro(state: &AppState) -> Option<Arc<Distribution>> {
    state.distro.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Muda a config com a distribuição aberta, grava e devolve o que a tela mostra.
fn change_view(
    state: &AppState,
    change: impl FnOnce(&mut Config, &Distribution) -> Result<(), String>,
) -> Result<DistroView, String> {
    let d = distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?;
    let c = update(state, |c| change(c, d.as_ref()))?;
    Ok(full_view(state, c, &d))
}

/// A visão dos servidores com os modpacks dos jogadores. O modpack escolhido que sumiu sai da config, como no
/// `loadInstances` da 5.x. Recebe a trava para soltar antes de gravar.
pub(crate) fn full_view(state: &AppState, c: MutexGuard<'_, Config>, d: &Distribution) -> DistroView {
    let mut v = view::view(&c, d, ram::total_memory());
    let Ok(data) = crate::play::data_dir_of(&c) else { return v };
    let missing = !instances::view::add(&mut v, &c, &data);
    drop(c);
    if missing {
        if let Err(e) = update(state, |c| {
            c.set_selected_instance(None);
            Ok(())
        }) {
            eprintln!("[modpacks] {e}");
        }
    }
    v
}

/// A visão de agora, sem mudar nada.
pub(crate) fn current_view(state: &AppState) -> Result<DistroView, String> {
    let d = distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?;
    Ok(full_view(state, lock(state), &d))
}

// async: gravar (fsync) e abrir a pasta não podem travar a thread principal.
#[tauri::command(async)]
pub fn boot_snapshot(app: AppHandle, state: State<'_, AppState>) -> Snapshot {
    let c = lock(&state);
    Snapshot {
        app_version: app.package_info().version.to_string(),
        // electron.ts boot: sem conta nenhuma também abre o primeiro acesso.
        first_launch: state.first_launch || !c.has_accounts(),
        launcher_settings: c.launcher_settings(),
        game_settings: c.game_settings(&[], ram::total_memory()),
        language: c.language(),
        maximized: c.maximized(),
        accounts: c.accounts(),
    }
}

#[tauri::command(async)]
pub fn set_launcher_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<LauncherSettings, String> {
    let settings = update(&state, |c| c.set_launcher_setting(&key, &value).map_err(|e| e.to_string()))?.launcher_settings();
    // A 5.x atualiza o Discord quando o jogador liga ou desliga o status.
    if key == "discordPresence" {
        crate::play::launcher_presence(&state, false);
    }
    Ok(settings)
}

#[tauri::command(async)]
pub fn set_game_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<GameSettings, String> {
    let d = distro(&state);
    let total = ram::total_memory();
    let c = update(&state, |c| {
        match key.as_str() {
            "performancePreset" => c.set_performance_preset(value.as_str().unwrap_or_default(), total),
            _ => c.set_game_setting(&key, &value),
        }
        .map_err(|e| e.to_string())?;
        // Como na 5.x: memória e janela globais valem para todos os perfis.
        if let Some(d) = &d {
            sync::apply_game_settings(c, d, total);
        }
        Ok(())
    })?;
    let rams = d.as_deref().map(sync::rams).unwrap_or_default();
    Ok(c.game_settings(&rams, total))
}

#[tauri::command(async)]
pub fn set_language(state: State<'_, AppState>, lang: String) -> Result<(), String> {
    update(&state, |c| {
        c.set_language(&lang);
        Ok(())
    })
    .map(drop)
}

#[tauri::command(async)]
pub fn set_maximized(state: State<'_, AppState>, maximized: bool) -> Result<(), String> {
    update(&state, |c| {
        c.set_maximized(maximized);
        Ok(())
    })
    .map(drop)
}

#[tauri::command(async)]
pub fn open_data_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let dir = lock(&state).launcher_settings().data_directory;
    app.opener().open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

/// Boot e "atualizar lista". Sem servidor e sem cópia local, fica a distribuição já aberta; sem nenhuma, erro.
/// `refreshDistributionOrFallback` + `syncDistribution`: a distribuição nova (ou a da memória, se o site falhar) e
/// a config acertada com ela.
pub(crate) async fn refresh_distribution(state: &AppState) -> Result<(Arc<Distribution>, DistroView), String> {
    let fresh = fetch::load(fetch::REMOTE_URL, &state.launcher_dir).await.map(Arc::new);
    let d = match fresh {
        Some(d) => {
            *state.distro.lock().unwrap_or_else(PoisonError::into_inner) = Some(d.clone());
            d
        }
        None => distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?,
    };
    let total = ram::total_memory();
    let c = update(state, |c| {
        migrate_server_ids(c, &d);
        sync::sync(c, &d, total, &profiles::now_iso());
        Ok(())
    })?;
    let v = full_view(state, c, &d);
    Ok((d, v))
}

/// Leva o `<id>-<versão>` da 5.x para o id fixo antes do `sync` largar os ids que saíram da distribuição
/// (configmanager.js: migrateServerIds). Uma falha fica no log e tenta de novo no próximo carregamento.
fn migrate_server_ids(c: &mut Config, d: &Distribution) {
    let Ok(data) = crate::play::data_dir_of(c) else { return };
    let ids: Vec<&str> = d.servers.iter().map(|s| s.id()).collect();
    let m = c.migrate_versioned_ids(&ids, &data, &profiles::now_iso());
    for x in &m.moved {
        eprintln!("[migração] {} passou para {}", x.from, x.to);
    }
    if let Some(e) = m.error {
        eprintln!("[migração] não foi possível mudar o id de um servidor, tenta de novo no próximo carregamento: {e}");
    }
}

#[tauri::command]
pub async fn load_distribution(app: AppHandle, state: State<'_, AppState>) -> Result<DistroView, String> {
    crate::instances::allow_instances(&app, &state);
    let (_, v) = refresh_distribution(&state).await?;
    // O boot da 5.x põe o "No launcher" no Discord depois de carregar a distribuição.
    crate::play::launcher_presence(&state, false);
    Ok(v)
}

#[tauri::command(async)]
pub fn select_server(state: State<'_, AppState>, id: String) -> Result<DistroView, String> {
    let modpack = store::is_id(&id);
    change_view(&state, |c, d| {
        if modpack {
            let data = crate::play::data_dir_of(c).map_err(|e| e.message)?;
            if store::get(&data, &id).is_none() {
                return Err("Este modpack foi apagado.".into());
            }
            c.set_selected_instance(Some(&id));
            return Ok(());
        }
        if d.server(&id).is_none() {
            return Err("Este servidor não está mais na distribuição.".into());
        }
        c.set_selected_instance(None);
        c.set_selected_server(&id);
        Ok(())
    })
    // O status segue o que está escolhido: servidor oficial ou modpack do jogador.
    .inspect(|_| crate::play::launcher_presence(&state, false))
}

#[tauri::command(async)]
pub fn select_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    // Um modpack tem um perfil só.
    if store::is_id(&server_id) {
        return current_view(&state);
    }
    change_view(&state, |c, _| c.select_profile(&server_id, &profile_id, &profiles::now_iso()))
}

#[tauri::command(async)]
pub fn update_profile(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    name: Option<String>,
    icon: Option<String>,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.update_profile(&server_id, &profile_id, name.as_deref(), icon.as_deref(), &profiles::now_iso())
    })
}

#[tauri::command(async)]
pub fn remove_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    // O jogo não diz qual perfil abriu: com qualquer jogo aberto, recusa.
    let _hold = crate::play::hold(&state, "Feche o jogo antes de excluir o perfil.").map_err(|e| e.message().to_string())?;
    // A pasta vai para a lixeira; se não der, recusa (nunca apaga de vez).
    let trash = |p: &std::path::Path| {
        launcher_core::instance::move_to_trash(p).map_err(|e| {
            eprintln!("[perfis] {e}");
            "Feche o jogo e outros programas que usam a pasta e tente de novo.".to_string()
        })
    };
    change_view(&state, |c, _| {
        let data = crate::play::data_dir_of(c).map_err(|e| e.message().to_string())?;
        launcher_core::instance::remove_profile(c, &data, &server_id, &profile_id, &profiles::now_iso(), &trash)
    })
}

#[tauri::command(async)]
pub fn set_pack_mod_enabled(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    path: Vec<String>,
    enabled: bool,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.set_pack_mod_enabled(&profiles::config_key(&server_id, &profile_id), &path, enabled);
        Ok(())
    })
}

/// Erro com título para a tela (UserError do lado da interface).
#[derive(Serialize, Debug, Clone)]
pub struct UserErr {
    title: String,
    message: String,
    /// Valores que a tela põe no texto depois de traduzir (`{title}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    vars: Option<std::collections::BTreeMap<&'static str, String>>,
    /// Qual erro foi, para a tela mostrar o que fazer (hoje só no login da Microsoft).
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
}

impl UserErr {
    pub(crate) fn new(title: &str, message: impl Into<String>) -> Self {
        UserErr { title: title.into(), message: message.into(), vars: None, code: None }
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn with_var(mut self, key: &'static str, value: &str) -> Self {
        self.vars.get_or_insert_with(Default::default).insert(key, value.to_string());
        self
    }

    pub(crate) fn with_title_var(mut self, title: Option<&str>) -> Self {
        self.vars = title.map(|t| [("title", t.to_string())].into());
        self
    }
}

impl From<microsoft::AuthError> for UserErr {
    fn from(e: microsoft::AuthError) -> Self {
        let code = match e.code {
            microsoft::ErrorCode::NoProfile => "noProfile",
            microsoft::ErrorCode::NoXboxAccount => "noXboxAccount",
            microsoft::ErrorCode::XblBanned => "xblBanned",
            microsoft::ErrorCode::Under18 => "under18",
            microsoft::ErrorCode::Unknown => "unknown",
        };
        UserErr { code: Some(code), ..UserErr::new(e.title(), e.description()) }
    }
}

/// A conta que entrou e a lista já com ela.
#[derive(Serialize)]
pub struct LoginReply {
    account: AccountInfo,
    accounts: AccountsView,
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default()
}

/// electron.ts loginOffline: /^[a-zA-Z0-9_]{3,16}$/.
fn valid_offline_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[tauri::command(async)]
pub fn select_account(state: State<'_, AppState>, id: String) -> Result<AccountsView, String> {
    let c = update(&state, |c| {
        c.select_account(&id);
        Ok(())
    })?;
    Ok(c.accounts())
}

/// electron.ts validateSelectedAccount: sem conta selecionada, ou em qualquer erro, a conta vale.
/// `AuthManager.validateSelected`: renova a sessão Microsoft se precisar. Sem conta ou sem rede, vale.
pub(crate) async fn validate_selected(state: &AppState) -> bool {
    let Some(account) = lock(state).selected_account().cloned() else {
        return true;
    };
    let Ok(client) = microsoft::client() else {
        return true;
    };
    match auth::validate(&client, &microsoft::Endpoints::live(), &account, now_ms()).await {
        auth::Validation::Valid => true,
        auth::Validation::Expired => false,
        auth::Validation::Refreshed(t) => {
            let uuid = account["uuid"].as_str().unwrap_or_default();
            // Na 5.x a falha ao gravar também cai no "vale": a sessão nova só não fica para a próxima abertura.
            if let Err(e) = update(state, |c| {
                c.update_microsoft_account(uuid, &t);
                Ok(())
            }) {
                eprintln!("[contas] não gravou a sessão renovada: {e}");
            }
            true
        }
    }
}

#[tauri::command]
pub async fn validate_selected_account(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(validate_selected(&state).await)
}

#[tauri::command(async)]
pub fn login_offline(state: State<'_, AppState>, name: String) -> Result<LoginReply, UserErr> {
    if !valid_offline_name(&name) {
        return Err(UserErr::new("Nome inválido", "Use de 3 a 16 letras, números ou _."));
    }
    let mut account = None;
    let c = update(&state, |c| {
        account = Some(c.add_offline_account(&name));
        Ok(())
    })
    .map_err(|e| UserErr::new("Não foi possível criar a conta", e))?;
    Ok(LoginReply { account: account.expect("conta criada"), accounts: c.accounts() })
}

/// electron.ts loginMicrosoft: `None` quando o jogador fechou a janela ou recusou o acesso.
#[tauri::command]
pub async fn login_microsoft(app: AppHandle, state: State<'_, AppState>) -> Result<Option<LoginReply>, UserErr> {
    const FAILED: &str = "Não foi possível entrar com a Microsoft";
    let request = microsoft::LoginRequest::new()?;
    let query = match msft::login(&app, &request.url()).await.map_err(|e| UserErr::new(FAILED, e))? {
        msft::Login::NotFinished => return Ok(None),
        msft::Login::AlreadyOpen => {
            return Err(UserErr::new("Login já aberto", "A janela de login da Microsoft já está aberta."))
        }
        msft::Login::Query(q) => q,
    };
    if let Some(error) = query.get("error") {
        if error == "access_denied" {
            return Ok(None);
        }
        let text = query.get("error_description").unwrap_or(error);
        return Err(UserErr::new("Erro no login da Microsoft", strip_tags(text)));
    }
    if query.get("state") != Some(&request.state) {
        return Err(UserErr::new(FAILED, "A resposta da Microsoft não é deste login. Tente entrar de novo."));
    }
    let code = query.get("code").map(String::as_str).unwrap_or_default();
    let new = auth::login(&microsoft::client()?, &microsoft::Endpoints::live(), code, &request.verifier, now_ms()).await?;
    let mut account = None;
    let c = update(&state, |c| {
        account = Some(c.add_microsoft_account(&new));
        Ok(())
    })
    .map_err(|e| UserErr::new(FAILED, e))?;
    Ok(Some(LoginReply { account: account.expect("conta criada"), accounts: c.accounts() }))
}

/// electron.ts logout: `None` quando o jogador fechou a janela da Microsoft antes de sair; a conta fica.
#[tauri::command]
pub async fn logout(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Option<AccountsView>, UserErr> {
    const FAILED: &str = "Não foi possível sair da conta";
    let kind = {
        let c = lock(&state);
        match c.account(&id) {
            None => return Ok(Some(c.accounts())),
            Some(a) => a["type"].as_str().unwrap_or_default().to_string(),
        }
    };
    if kind == "microsoft" {
        match msft::logout(&app).await.map_err(|e| UserErr::new(FAILED, e))? {
            msft::Logout::Done => {}
            msft::Logout::NotFinished => return Ok(None),
            msft::Logout::AlreadyOpen => {
                return Err(UserErr::new("Logout já aberto", "A janela de logout da Microsoft já está aberta."))
            }
        }
    }
    // shortcut: conta Mojang (legado) sai sem invalidar o token no servidor da Mojang, que não existe mais.
    let c = update(&state, |c| {
        c.remove_account(&id);
        Ok(())
    })
    .map_err(|e| UserErr::new(FAILED, e))?;
    Ok(Some(c.accounts()))
}

// ---- Fase 2c: status, notícias, notificações e changelog ----

#[derive(Default)]
pub struct FeedState {
    feed: Option<notifications::Feed>,
    etag: Option<String>,
    clock: Option<notifications::Clock>,
}

fn feed_lock(state: &AppState) -> MutexGuard<'_, FeedState> {
    state.feed.lock().unwrap_or_else(PoisonError::into_inner)
}

fn app_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Como a 5.x: a variável de ambiente troca a URL (testes e conferência).
fn env_url(var: &str, default: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| default.to_string())
}

/// O convite do Discord da distribuição (`discord.inviteUrl`, só https): o "Precisa de ajuda?" dos erros.
#[tauri::command]
pub fn help_link(state: State<'_, AppState>) -> Option<String> {
    let d = distro(&state)?;
    d.raw["discord"]["inviteUrl"].as_str().filter(|u| u.starts_with("https://")).map(str::to_string)
}

#[tauri::command]
pub async fn server_status(state: State<'_, AppState>, server_id: String) -> Result<Option<status::Status>, String> {
    let address = distro(&state).and_then(|d| d.server(&server_id).and_then(|s| s.raw["address"].as_str().map(str::to_string)));
    Ok(match address {
        Some(a) => status::server_status(&a).await,
        None => None,
    })
}

/// O estado que o site publica (manutenção, reinício); vazio sem resposta.
#[tauri::command]
pub async fn site_status(app: AppHandle) -> Result<Vec<status::SiteServer>, String> {
    let client = feeds::client(&app_version(&app))?;
    Ok(status::site_status(&client, &env_url("OBLYVIUM_STATUS_URL", status::SITE_URL)).await)
}

#[tauri::command]
pub async fn load_news(app: AppHandle, state: State<'_, AppState>) -> Result<Option<Vec<news::Article>>, String> {
    let rss = distro(&state).and_then(|d| d.raw["rss"].as_str().map(str::to_string));
    let client = feeds::client(&app_version(&app))?;
    Ok(state.news.get(&client, rss.as_deref()).await)
}

/// electron.ts pollFeed: lê o feed (com ETag), guarda, limpa os vistos que saíram e devolve o que mostrar agora.
#[tauri::command]
pub async fn poll_feed(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<notifications::Item>, String> {
    let etag = feed_lock(&state).etag.clone();
    let url = env_url("OBLYVIUM_NOTIFICATIONS_URL", notifications::FEED_URL);
    let fetched = match feeds::client(&app_version(&app)) {
        Ok(c) => notifications::fetch_feed(&c, &url, etag.as_deref()).await,
        Err(e) => Err(e),
    };
    match fetched {
        Ok(notifications::Fetched::Changed { feed, etag, clock }) => {
            // Ler e gravar na mesma trava: um mark_feed_seen no meio não perde o id.
            let mut c = lock(&state);
            let seen = c.notifications_seen();
            let pruned = notifications::prune_seen(&seen, &feed);
            if pruned != seen {
                let mut next = c.clone();
                next.set_notifications_seen(&pruned);
                match next.save() {
                    Ok(()) => *c = next,
                    Err(e) => eprintln!("[feed] não foi possível gravar a config: {e}"),
                }
            }
            drop(c);
            let mut f = feed_lock(&state);
            f.feed = Some(feed);
            f.etag = etag;
            f.clock = Some(clock);
        }
        Ok(notifications::Fetched::Unchanged { clock }) => {
            if clock.is_some() {
                feed_lock(&state).clock = clock;
            }
        }
        // Sem feed agora: mostra o que já tinha.
        Err(e) => eprintln!("[feed] {e}"),
    }
    let f = feed_lock(&state);
    let (Some(feed), Some(clock)) = (&f.feed, &f.clock) else { return Ok(Vec::new()) };
    let c = lock(&state);
    let seen: HashSet<String> = c.notifications_seen().into_iter().collect();
    Ok(notifications::pending_items(feed, c.selected_server(), &seen, notifications::feed_clock(clock, Instant::now())))
}

#[tauri::command(async)]
pub fn mark_feed_seen(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    update(&state, |c| {
        // Como o Set da 5.x: tira repetidos que já estavam gravados.
        let mut seen: Vec<String> = Vec::new();
        for id in c.notifications_seen().into_iter().chain(ids) {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        c.set_notifications_seen(&seen);
        Ok(())
    })
    .map(drop)
}

/// `ChangelogRelease` da interface (changelog::Release guarda as notas em texto; a tela recebe os blocos).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseView {
    version: String,
    title: String,
    blocks: Vec<changelog::Block>,
    published_at: String,
}

/// As notas da versão em execução; sem notas ou com erro, `None` (electron.ts changelog).
#[tauri::command]
pub async fn load_changelog(app: AppHandle, state: State<'_, AppState>) -> Result<Option<ReleaseView>, String> {
    let version = app_version(&app);
    let client = feeds::client(&version)?;
    let url = env_url("OBLYVIUM_CHANGELOG_URL", changelog::CHANGELOG_URL);
    let log = match state.changelog.get(&client, &url).await {
        Ok(log) => log,
        Err(e) => {
            eprintln!("[changelog] {e}");
            return Ok(None);
        }
    };
    Ok(changelog::find_release(&log, &version).map(|r| ReleaseView {
        version: r.version.clone(),
        title: r.title.clone(),
        blocks: changelog::note_blocks(&r.notes),
        published_at: r.published_at.clone(),
    }))
}

/// Só http e https, no navegador do sistema (electron.ts openExternal); o resto é ignorado.
#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    let Some(href) = feeds::text::web_url(&url) else { return Ok(()) };
    app.opener().open_url(href, None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{migrate_server_ids, valid_offline_name};
    use launcher_core::distro::Distribution;

    #[test]
    fn distribution_load_moves_a_5x_versioned_server_to_its_fixed_id() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = launcher_core::config::load(&tmp.path().join("launcher"), &tmp.path().join("sys"), false).unwrap().config;
        c.ensure_profiles("oblyvium-26.3", "2026-12-10T12:00:00.000Z");
        let data = crate::play::data_dir_of(&c).unwrap();
        std::fs::create_dir_all(data.join("instances/oblyvium-26.3/saves/Mundo")).unwrap();
        let d = Distribution::parse(serde_json::json!({ "servers": [{ "id": "oblyvium" }] })).unwrap();
        migrate_server_ids(&mut c, &d);
        assert!(data.join("instances/oblyvium/saves/Mundo").is_dir());
        assert!(!data.join("instances/oblyvium-26.3").exists());
    }

    #[test]
    fn a_microsoft_error_tells_the_screen_which_one_it_was() {
        let e = launcher_core::auth::microsoft::AuthError { code: launcher_core::auth::microsoft::ErrorCode::Under18, status: Some(400) };
        let v = serde_json::to_value(super::UserErr::from(e)).unwrap();
        assert_eq!(v["code"], "under18");
        assert!(serde_json::to_value(super::UserErr::new("a", "b")).unwrap().get("code").is_none());
    }

    #[test]
    fn offline_name_follows_the_5x_rule() {
        assert!(valid_offline_name("Steve_01"));
        assert!(valid_offline_name("abc"));
        assert!(!valid_offline_name("ab"));
        assert!(!valid_offline_name("a234567890123456X"));
        assert!(!valid_offline_name("com espaço"));
        assert!(!valid_offline_name("çedilha"));
    }
}
