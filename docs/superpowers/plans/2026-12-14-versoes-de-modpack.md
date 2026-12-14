# Versões de modpack (6.0) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Modpacks do Modrinth e do CurseForge no 6.0 avisam versão nova, atualizam com um botão, deixam escolher qualquer versão (na instalação e depois) e voltam à anterior pelo backup.

**Architecture:** Um módulo novo no core, `instances/switch.rs`, faz a troca: backup → baixa o arquivo da versão instalada e o da escolhida → monta a nova numa pasta temporária → remove os arquivos do pack antigo (pela lista do índice antigo, mais `.disabled` e mods do mesmo projeto) → move a nova → grava o registro. Qualquer erro restaura o backup. Listar versões fica no `Modrinth`/`CurseForge`; a casca Tauri ganha comandos; a interface ganha aviso, diálogo de versões, "Voltar" e seletor no Descobrir.

**Tech Stack:** Rust (tokio, reqwest, zip, serde_json), Tauri 2 commands, React + TypeScript + zustand.

**Spec:** `docs/superpowers/specs/2026-12-14-versoes-de-modpack-design.md`

**Worktree:** `E:\Oblyvium-Projects\OblyviumLauncher-modpack`, branch `feat/modpack-versoes` (base `teste/tudo-junto` 0afc99e).

## Global Constraints

- Só o 6.0: `crates/launcher-core`, `src-tauri`, `ui/src`. Não mexer em `app/assets/js` (5.x).
- Só `source.kind` `modrinth` e `curseforge`; `mrpack` (importado de arquivo) não ganha versões.
- Nada automático: troca só por ação do jogador.
- "O pack manda": arquivos do pack antigo saem, os da versão escolhida entram, configs do pack inclusive.
- Ficam sempre os mods/resourcepacks/shaders do jogador e os `saves`.
- Numa troca nunca são removidos nem sobrescritos: `saves/`, `options.txt`, `servers.dat`, `screenshots/`.
- Mod do pack com `.disabled` ou atualizado pelo jogador (mesmo projeto, outro nome) conta como do pack; se a versão nova traz o projeto e ele estava desligado, entra desligado.
- Backup: um por modpack, substitui o anterior; fora `logs`, `crash-reports`, `screenshots`; `saves` entra.
- Aviso só quando a versão mais nova (regra do `modpack_version`/`modpack_file`: release primeiro) é **mais nova pela data** que a instalada.
- Troca do CurseForge com arquivos bloqueados: modpack continua na lista, Jogar travado, "Cancelar" e "Voltar" restauram o backup; marca própria `.trocando`, nunca `.importando`.
- Conferências de sempre: `allowed_url`/`checked_url`, hash de cada arquivo, `join` (caminho seguro).
- Texto do jogador em pt-BR com chave em `ui/src/i18n/en.ts` e `es.ts`; `npm run i18n:check` passa. Identificadores em inglês.
- Testes sem internet: `testserver::serve_fn`/`serve_routes` e os falsos `modrinth/fake.rs`, `curseforge/fake.rs`.
- Commits locais com trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; nada de push.

## Review Focus

1. Pack cujo `overrides/` traz `saves/MundoX/level.dat` ou `options.txt`, e jogador já tem os seus → troca não toca nos dele. (Teste na Task 3.)
2. Rede cai no meio do download da versão nova → instância idêntica à de antes, byte a byte nos arquivos do pack e nos `saves`. (Teste na Task 5.)
3. Jogador atualizou `sodium-0.5.jar` para `sodium-0.6.jar` pela tela de conteúdo, e a versão nova do pack traz `sodium-0.7.jar` → só sobra o 0.7. (Teste na Task 3.)
4. "Cancelar" na tela "Faltam N arquivos" de uma **troca** → restaura o backup, não apaga a pasta. (Teste na Task 5.)
5. Jogador voltou de propósito para uma versão antiga → o aviso aparece (há mais nova); jogador instalou um beta mais novo que a última release → aviso não aparece. (Teste na Task 1.)

---

### Task 1: Listar versões e decidir o aviso

**Files:**
- Modify: `crates/launcher-core/src/modrinth/mod.rs` (perto de `modpack_version`, ~l.447)
- Modify: `crates/launcher-core/src/curseforge/modpack.rs` (perto de `modpack_file`, ~l.138)
- Create: `crates/launcher-core/src/instances/switch.rs`
- Modify: `crates/launcher-core/src/instances/mod.rs` (`pub mod switch;`)

**Interfaces:**
- Produces:
  - `Modrinth::modpack_versions(&self, project_id: &str) -> Result<Vec<Version>, ContentError>` — `project/{id}/version` filtrado pelos loaders de hoje (fabric/forge/neoforge/minecraft), na ordem da API (mais nova primeiro). `modpack_version` passa a ser: release primeiro desta lista, senão a primeira.
  - `Modrinth::version(&self, id: &str) -> Result<Version, ContentError>` — `GET version/{id}`.
  - `CurseForge::modpack_files(&self, id: &str) -> Result<Vec<CfFile>, ContentError>` — os `is_available` de `v1/mods/{id}/files?pageSize=50`, ordenados por `file_date` desc. `modpack_file` passa a escolher desta lista (release primeiro).
  - em `switch.rs`:
    ```rust
    #[derive(Clone, Debug, PartialEq, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PackVersion { pub id: String, pub name: String, pub mc_version: String, pub loader: String, pub date: String, pub release: bool }
    pub async fn versions(m: &Modrinth, cf: &CurseForge, project_id: &str) -> Result<Vec<PackVersion>, MrpackError>
    pub fn installed_version(source: &Value) -> Option<(String, String)> // (projectId, versionId|fileId como texto); None para mrpack/sem fonte
    pub fn update_available<'a>(installed: &str, list: &'a [PackVersion]) -> Option<&'a PackVersion>
    ```
  - `versions` despacha por `curseforge::is_id(project_id)`. Modrinth: `id`=version.id, `name`=version_number, `mc_version`=primeira de `game_versions`, `loader`=primeiro loader ≠ `minecraft` (senão `vanilla`), `date`=date_published, `release`=version_type=="release". CurseForge: `id`=file.id em texto, `name`=display_name, `mc_version`/`loader` tirados de `game_versions` (a que parece versão do MC e a que é loader em minúsculas; vazio se não houver), `date`=file_date, `release`=release_type==RELEASE.
  - `update_available`: candidata = primeira com `release`, senão a primeira; devolve `Some` só se `candidata.id != installed` e (instalada não está na lista **ou** `candidata.date > instalada.date`, comparando o texto ISO).

- [ ] **Step 1: Testes que falham** em `switch.rs`:
  - `update_available_shows_newer_release`: lista `[v3 release 2026-12-10, v2 release 2026-11-01, v1 release 2026-10-01]`, instalada `v2` → `Some(v3)`.
  - `update_available_after_going_back`: instalada `v1` → `Some(v3)`.
  - `update_available_ignores_older_release_when_on_newer_beta`: `[b4 beta 2026-12-12, v3 release 2026-12-10]`, instalada `b4` → `None`.
  - `update_available_when_installed_vanished`: instalada `zz` → `Some(v3)`.
  - `update_available_none_when_latest`: instalada `v3` → `None`.
  - `installed_version_reads_sources`: `{"kind":"modrinth","projectId":"AB","versionId":"X1"}` → `("AB","X1")`; `{"kind":"curseforge","projectId":"cf:900","fileId":5}` → `("cf:900","5")`; `{"kind":"mrpack"}` → `None`.
  - Em `modrinth/mod.rs` tests: `modpack_versions_keeps_api_order_and_drops_quilt` (servidor de teste com 3 versões, uma só `quilt`) → 2 versões na ordem; `modpack_version` continua devolvendo a primeira release.
  - Em `curseforge/modpack.rs` tests: `modpack_files_sorted_newest_first_and_available_only`.
- [ ] **Step 2:** `cargo test -p launcher-core switch:: modpack_versions modpack_files` → FAIL (não existe).
- [ ] **Step 3:** Implementar as funções acima.
- [ ] **Step 4:** `cargo test -p launcher-core` → PASS (os testes antigos de `modpack_version`/`modpack_file` continuam verdes).
- [ ] **Step 5:** Commit `feat(modpacks): listar versões do pack e decidir o aviso de versão nova`.

### Task 2: Instalar uma versão escolhida

**Files:**
- Modify: `crates/launcher-core/src/instances/mrpack.rs` (`install_from_modrinth`, ~l.362)
- Modify: `crates/launcher-core/src/curseforge/modpack.rs` (`install`, ~l.149)
- Modify: `src-tauri/src/instances.rs` (`install_modpack`, ~l.266)

**Interfaces:**
- Consumes: `Modrinth::version`, `CurseForge::files` (já existe).
- Produces: `install_from_modrinth(..., project_id: &str, version_id: Option<&str>, url_ok, cancel, events)` e `curseforge::modpack::install(cf, m, client, data, project_id, file_id: Option<u64>, cancel, events)`. `None` = comportamento de hoje. Com `Some`, a versão vem de `version(id)`/`files(&[id])` e é **recusada** (`MrpackError::NotModpack`) se `project_id`/`mod_id` não for o do projeto pedido, ou se o arquivo CF não for `is_available`. Comando `install_modpack(project_id, version_id: Option<String>, events)`; para CF o texto é convertido em `u64` (falha → erro "Versão inválida").

- [ ] **Step 1: Testes que falham:** `install_from_modrinth_takes_chosen_version` (servidor com 2 versões; escolhe a antiga; `source.versionId` = a antiga) e `install_from_modrinth_refuses_version_of_other_project`; `cf_install_takes_chosen_file` e `cf_install_refuses_file_of_other_mod`.
- [ ] **Step 2:** `cargo test -p launcher-core chosen` → FAIL (assinatura).
- [ ] **Step 3:** Implementar; ajustar os chamadores existentes (testes e `src-tauri`) passando `None`.
- [ ] **Step 4:** `cargo test -p launcher-core` e `cargo check -p oblyvium-launcher` (nome do pacote em `src-tauri/Cargo.toml`) → PASS.
- [ ] **Step 5:** Commit `feat(modpacks): instalar uma versão escolhida do pack`.

### Task 3: O que é do pack e como sai

**Files:**
- Modify: `crates/launcher-core/src/instances/switch.rs`
- Modify: `crates/launcher-core/src/modrinth/mod.rs` (extrair de `identify_files` a busca por hash)

**Interfaces:**
- Produces:
  ```rust
  pub const KEEP: [&str; 4] = ["saves", "options.txt", "servers.dat", "screenshots"];
  pub fn is_kept(rel: &str) -> bool // primeiro segmento em KEEP
  #[derive(Debug, Default, PartialEq)]
  pub struct PackFiles { pub paths: BTreeSet<String>, pub projects: HashSet<String> }
  pub fn mrpack_files(index: &Value, z: &mut mrpack::Archive) -> Result<PackFiles, MrpackError>   // paths: files[].path (env.client != unsupported) + entradas de overrides/ e client-overrides/ sem o prefixo; projects vazio (preenchido pela Task 5 via hashes)
  pub fn cf_files(manifest: &Manifest, names: &HashMap<u64, (String /*folder*/, String /*file_name*/)>, z: &mut mrpack::Archive) -> Result<PackFiles, MrpackError> // paths: "{folder}/{file_name}" de cada arquivo + overrides; projects: "cf:{projectID}"
  /// Remove do `game_dir` o que é do pack antigo. `owners`: caminho relativo (mods/, resourcepacks/, shaderpacks/) → projeto, dos arquivos que estão lá agora.
  /// Devolve os projetos que estavam desligados (`.disabled`).
  pub fn remove_pack(game_dir: &Path, old: &PackFiles, owners: &HashMap<String, String>) -> Result<HashSet<String>, MrpackError>
  pub fn disable_projects(game_dir: &Path, new_owners: &HashMap<String, String>, disabled: &HashSet<String>) -> Result<(), MrpackError> // renomeia para `.disabled` os arquivos novos cujo projeto está em `disabled`
  ```
  - `Modrinth::projects_by_sha1(&self, sha1: &[String]) -> Result<HashMap<String, String>, ContentError>` (sha1 → project_id), com o mesmo cache; `identify_files` passa a usá-la.
- Regras de `remove_pack`: para cada `p` em `old.paths` com `!is_kept(p)`: apaga `p` e `p.disabled` se existirem (via `mrpack::join`). Depois, para cada `(rel, proj)` em `owners` com `proj ∈ old.projects` e `!is_kept(rel)`: apaga `rel`. Um projeto conta como desligado se algum arquivo apagado dele terminava em `.disabled`. Pastas que ficam vazias são apagadas, menos a raiz e as de `KEEP`.

- [ ] **Step 1: Testes que falham** (pasta temporária, sem rede):
  - `remove_pack_keeps_player_mods_and_saves`: jogo com `mods/a.jar` (pack), `mods/meu.jar` (jogador), `config/a.toml` (pack), `saves/W/level.dat`; old.paths = {`mods/a.jar`,`config/a.toml`,`saves/W/level.dat`} → sobra `mods/meu.jar` e `saves/W/level.dat`; `config/` some.
  - `remove_pack_takes_disabled_and_updated_copies`: `mods/a.jar.disabled` (pack, desligado) e `mods/sodium-0.6.jar` com owner `P_SODIUM` ∈ old.projects → os dois saem; retorno contém o projeto de `a` (via owners `mods/a.jar.disabled`→`P_A`).
  - `remove_pack_never_touches_options_or_servers`: old.paths contém `options.txt`, `servers.dat` → continuam lá.
  - `disable_projects_renames_new_file`: novo `mods/a-2.jar` com owner `P_A`, disabled={`P_A`} → vira `mods/a-2.jar.disabled`.
  - `mrpack_files_lists_files_and_overrides` e `cf_files_lists_files_overrides_and_projects` com zips montados no teste (helper `pack` que já existe em `mrpack.rs` tests pode ser copiado).
- [ ] **Step 2:** `cargo test -p launcher-core switch::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p launcher-core` → PASS.
- [ ] **Step 5:** Commit `feat(modpacks): saber o que é do pack e tirar só isso na troca`.

### Task 4: Backup, restaurar e voltar

**Files:**
- Modify: `crates/launcher-core/src/instances/store.rs` (`copy_tree` vira `pub(crate)`)
- Modify: `crates/launcher-core/src/instances/switch.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn backup_dir(data: &Path, id: &str) -> Result<PathBuf, MrpackError> // <dados>/instancias/.backup/<id>
  pub fn make_backup(data: &Path, id: &str) -> Result<(), MrpackError>     // apaga o backup anterior; copia instancia.json, ícone e jogo/ (sem logs, crash-reports, screenshots)
  pub fn restore_backup(data: &Path, id: &str) -> Result<Instance, MrpackError> // jogo/ vira o do backup (logs, crash-reports, screenshots atuais ficam); instancia.json volta; apaga o backup e as marcas .trocando/.faltando.json
  pub fn backup_version(data: &Path, id: &str) -> Option<String> // `source.version` do instancia.json do backup
  ```
  - `make_backup` copia primeiro para `.backup/<id>.tmp` e renomeia no fim: backup pela metade nunca substitui um bom.
  - `.backup` começa com ponto: `store::list` não pode listar como modpack (conferir `is_id`).

- [ ] **Step 1: Testes que falham:** `backup_then_restore_brings_back_files_and_record` (muda um mod, o `mcVersion` e `source`; restaura; tudo volta e o backup some); `backup_skips_logs_and_screenshots_but_keeps_saves`; `restore_keeps_new_screenshots`; `backup_version_reads_source_version`; `backup_dir_not_listed_as_instance` (`store::list` não traz nada de `.backup`).
- [ ] **Step 2:** `cargo test -p launcher-core switch::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p launcher-core` → PASS.
- [ ] **Step 5:** Commit `feat(modpacks): backup antes da troca e voltar à versão anterior`.

### Task 5: A troca

**Files:**
- Modify: `crates/launcher-core/src/instances/mrpack.rs` (`fill` recebe `game_dir: &Path` em vez de `data, id`; ícone sai para o `import_file`)
- Modify: `crates/launcher-core/src/curseforge/modpack.rs` (`fill` idem; `SWITCHING`; `cancel_pending` e `take_downloads`)
- Modify: `crates/launcher-core/src/instances/switch.rs`

**Interfaces:**
- Consumes: Tasks 1–4.
- Produces:
  ```rust
  pub struct Switched { pub instance: Instance, pub missing: Vec<Missing> }
  pub async fn switch(m: &Modrinth, cf: &CurseForge, client: &reqwest::Client, data: &Path, id: &str, version_id: &str, url_ok: &(dyn Fn(&str) -> bool + Sync), cancel: &AtomicBool, events: &Events<'_>) -> Result<Switched, MrpackError>
  ```
  - Em `curseforge/modpack.rs`: `pub(crate) const SWITCHING: &str = ".trocando";`. `take_downloads`, ao terminar, apaga `PENDING` e a marca que existir (`IMPORTING` ou `SWITCHING`). `cancel_pending`: com `SWITCHING` → `switch::restore_backup`; com `IMPORTING` → como hoje; sem nenhuma → `NotFound`. `pending_installs` só lista os que têm `IMPORTING` (os de troca aparecem pela página do modpack).
- Passos do `switch` (na ordem; os de 3 a 7 dentro de um bloco cujo erro chama `restore_backup` e devolve o erro original):
  1. `store::get` → `installed_version(source)`; `None` → `MrpackError::NotModpack`. Mesmo id que o instalado → `Ok` sem fazer nada.
  2. `make_backup`.
  3. Baixar para `<dados>/instancias/.baixando/` o arquivo da versão instalada e o da escolhida (Modrinth: `version(id)` → `primary_file`, sha512, `download_checked`; CF: `files(&[id])` → `checked_url`, `expected_hash`). Versão escolhida de outro projeto → `NotModpack`.
  4. `old = mrpack_files/cf_files` do arquivo antigo; para Modrinth, `old.projects = projects_by_sha1(sha1 de files[])`.
  5. Montar a nova em `.baixando/troca-<id>/` com o `fill` existente (recebe essa pasta); CF devolve `missing`.
  6. `owners` dos arquivos atuais em `mods/`, `resourcepacks/`, `shaderpacks/` (Modrinth: `identify_files` → `project_id`; CF: `identify_files` → `"cf:{project.id}"`); `disabled = remove_pack(game_dir, &old, &owners)`.
  7. Mover tudo da pasta montada para o `game_dir`, pulando caminhos `is_kept` que já existem no destino; `disable_projects` com os donos dos arquivos novos; `store::update` com `mcVersion`, `loader`, `loaderVersion` e `source` (mesmo formato da instalação: `versionId`/`fileId` e `version` novos).
  8. Apagar os arquivos baixados e a pasta montada (sempre, com erro ou não).
  9. CF com `missing` não vazio: grava `PENDING` e `SWITCHING` no diretório do modpack.
- Os textos de `events.status` reaproveitam os da instalação mais `"Fazendo backup do modpack"` e `"Trocando os arquivos do modpack"`.

- [ ] **Step 1: Testes que falham** (servidor de teste com dois `.mrpack` e dois zips CF; padrão dos testes já existentes nesses módulos):
  - `switch_modrinth_replaces_pack_files_and_keeps_player_files`: v1 traz `mods/a-1.jar`, `config/a.toml`=“v1”; jogador tem `mods/meu.jar` e `saves/W/level.dat`; troca para v2 (`mods/a-2.jar`, `config/a.toml`=“v2”) → existem `a-2.jar`, `meu.jar`, `level.dat`; não existe `a-1.jar`; `config/a.toml`=“v2”; `source.versionId`=v2; backup existe.
  - `switch_keeps_player_options_over_pack_override`: v2 traz `overrides/options.txt`; jogador tem o seu → o do jogador fica.
  - `switch_restores_everything_when_download_fails`: servidor devolve 500 para um arquivo de v2 → `Err`; arquivos e `instancia.json` iguais aos de antes; sem pasta `troca-*` nem arquivos em `.baixando`.
  - `switch_to_older_version_works`: instalada v2, troca para v1 → `source.versionId`=v1.
  - `switch_curseforge_with_blocked_file_waits_and_stays_listed`: v2 CF tem 1 arquivo sem `downloadUrl` → `missing.len()==1`; `store::list` ainda traz o modpack; `pending(...)` tem 1; existe `.trocando`.
  - `cancel_pending_of_switch_restores_backup`: depois do anterior, `cancel_pending` → pasta existe, `source.fileId` é o antigo, sem `.trocando`.
  - `take_downloads_finishes_switch`: arquivo certo na pasta Downloads de teste → `[]`, sem `.trocando`.
- [ ] **Step 2:** `cargo test -p launcher-core switch` → FAIL.
- [ ] **Step 3:** Implementar (refatorar os dois `fill` primeiro e rodar os testes antigos verdes antes de seguir).
- [ ] **Step 4:** `cargo test -p launcher-core` → PASS.
- [ ] **Step 5:** Commit `feat(modpacks): trocar a versão do pack com backup e volta automática em erro`.

### Task 6: Comandos do Tauri e Jogar travado

**Files:**
- Modify: `src-tauri/src/instances.rs`
- Modify: `src-tauri/src/main.rs` (registrar os comandos, junto de `instances::install_modpack`, ~l.164)
- Modify: `src-tauri/src/play.rs` (no `play`, ~l.737, antes de começar)

**Interfaces:**
- Consumes: Tasks 1, 2, 4, 5.
- Produces (comandos):
  - `modpack_versions(project_id: String) -> Vec<PackVersion>` — para o Descobrir.
  - `instance_versions(id: String) -> InstanceVersions` com `#[serde(rename_all="camelCase")] struct InstanceVersions { versions: Vec<PackVersion>, installed: String, update: Option<PackVersion>, backup: Option<String> }`. Sem fonte de projeto → `versions: []`, `installed: ""`, `update: None` (sem erro). Falha de rede → `versions: []`, `update: None`, com `backup` preenchido mesmo assim.
  - `switch_modpack(id: String, version_id: String, events: Channel<TaskEvent>) -> (Vec<Missing>, DistroView)` — segura `play::hold(&state, "Feche o jogo antes de trocar a versão do modpack.")` durante toda a troca. Título de erro: "Não foi possível trocar a versão".
  - `revert_modpack(id: String) -> DistroView` — mesmo `hold`; `switch::restore_backup`; sem backup → `UserErr` "Não há versão anterior".
  - `play`: se o selecionado é modpack (`store::is_id`) e `cfpack::pending(data, id)` não é vazio → `UserErr::new("Faltam arquivos", "Baixe os arquivos que faltam do modpack antes de jogar.")`.

- [ ] **Step 1:** Teste que falha em `src-tauri` (onde já existem testes de unidade do crate, se houver; senão em `switch.rs`): `instance_versions_without_project_source_is_empty` como função pura `pub fn instance_versions_of(source: Option<&Value>, list: Result<Vec<PackVersion>, _>, backup: Option<String>) -> InstanceVersions` no core (`switch.rs`), que o comando chama.
- [ ] **Step 2:** `cargo test -p launcher-core instance_versions` → FAIL.
- [ ] **Step 3:** Implementar o helper e os comandos; registrar no `main.rs`.
- [ ] **Step 4:** `cargo test -p launcher-core` e `cargo clippy --workspace -- -D warnings` → PASS.
- [ ] **Step 5:** Commit `feat(modpacks): comandos de versões, troca e volta; Jogar travado com arquivo faltando`.

### Task 7: Interface

**Files:**
- Modify: `ui/src/backend/types.ts`, `ui/src/backend/tauri.ts`, `ui/src/backend/mock.ts`, `ui/src/backend/electron.ts` (o Electron devolve vazio/erro "Disponível só no 6.0": a 5.x não tem)
- Modify: `ui/src/store/launcher.ts` (ação `switchModpack`, igual à `installModpack`: tarefa na barra, `missing` abre a tela "Faltam N arquivos")
- Modify: `ui/src/pages/instance.tsx`, `ui/src/pages/project.tsx`
- Modify: `ui/src/i18n/en.ts`, `ui/src/i18n/es.ts`

**Interfaces:**
- Consumes: comandos da Task 6.
- Produces (backend):
  ```ts
  export type PackVersion = { id: string; name: string; mcVersion: string; loader: string; date: string; release: boolean }
  modpackVersions(projectId: string): Promise<PackVersion[]>
  instanceVersions(id: string): Promise<{ versions: PackVersion[]; installed: string; update: PackVersion | null; backup: string | null }>
  installModpack(projectId: string, h: TaskHandlers, versionId?: string): Promise<string>
  switchModpack(id: string, versionId: string, h: TaskHandlers): Promise<MissingFile[]>
  revertModpack(id: string): Promise<void>
  ```
- Página do modpack (`instance.tsx`), usando `useAsync(() => backend().instanceVersions(id), [id, contentBump])`:
  - `update` → faixa "Versão nova disponível: {version}" com botão "Atualizar" (confirma com `confirm`: "Atualizar para {version}? Os arquivos do pack são trocados; seus mundos e mods ficam. Um backup é feito antes.").
  - botão "Versões" (só com `versions.length > 0`) → `Dialog` com a lista (nome · Minecraft · loader · data, "instalada" na atual, "beta" quando `!release`) e "Trocar" na escolhida, com a mesma confirmação.
  - `backup` → botão "Voltar à versão {version}" com `confirm`: "Voltar para {version}? O que mudou desde a troca, inclusive o progresso nos mundos, será perdido."
  - `modpackMissing(id)` não vazio → faixa "Faltam {n} arquivos" com botão que abre a mesma tela de hoje (`set({ missing: ... })`).
  - Todos os botões travados com o jogo aberto (`isBusy(launch.state)`), como os de hoje.
- Descobrir (`project.tsx`): ao lado de "Criar modpack", `SelectOption` com as versões de `modpackVersions(id)` (padrão: a primeira release); "Criar modpack" passa a versão escolhida.
- Textos novos (pt-BR, com en/es): "Versão nova disponível: {version}", "Atualizar", "Versões", "Trocar", "instalada", "beta", "Voltar à versão {version}", "Atualizar para {version}?", "Trocar para {version}?", "Os arquivos do pack são trocados; seus mundos e mods ficam. Um backup é feito antes.", "Voltar para {version}?", "O que mudou desde a troca, inclusive o progresso nos mundos, será perdido.", "Faltam {n} arquivos", "Versão trocada", "Fazendo backup do modpack", "Trocando os arquivos do modpack", "Não foi possível trocar a versão", "Não há versão anterior", "Faltam arquivos", "Baixe os arquivos que faltam do modpack antes de jogar.", "Feche o jogo antes de trocar a versão do modpack.", "Versão". Os que vêm do Rust entram na lista `external` do `ui/scripts/i18n-check.mjs`.

- [ ] **Step 1:** Implementar backend TS + store + páginas + i18n.
- [ ] **Step 2:** `cd ui && npx tsc --noEmit` → 0 erros; `npm run i18n:check` → 0 faltando; `npm test` → PASS.
- [ ] **Step 3:** `cd ui && npm run build` e `cargo build -p oblyvium-launcher` → sem erro.
- [ ] **Step 4: Teste manual na janela (Erick)**, fora do app do Claude: instalar um modpack do Modrinth numa versão antiga pelo Descobrir → aviso aparece → Atualizar → mundo e mod adicionado continuam → Voltar → volta à antiga. Repetir com um pack do CurseForge que tenha arquivo bloqueado → tela "Faltam" → Cancelar restaura.
- [ ] **Step 5:** Commit `feat(modpacks): aviso, versões e voltar na página do modpack; versão no Descobrir`.
