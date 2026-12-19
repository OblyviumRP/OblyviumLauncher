# Fase 3 — levantamento: download, verificação e Java (5.4.2)

# Brief: file check/download, Oblyvium content, Java runtime, folder writes (Electron → Rust)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. helios-core parts come from the real source in `node_modules/helios-core/dist` (paths below are relative to it as `helios/`). Launcher JS is under `app/assets/js/`.

**What Rust already has (crates/launcher-core):** distribution parse (`distro/mod.rs`), `Module {id, name, kind, required, versionless_id, version, sub_modules}` — **no `artifact` (url/MD5/size/path) and no local-path resolution yet**; effective Java options + Java 25 for MC 26+ (`distro/java.rs:62,95,109`); `is_managed_java` (`config/java.rs:104`); `DATA_DIR` and paths (`config/mod.rs`); profiles/config keys (`config/profiles.rs`); `remove_profile` only edits config (`config/profiles.rs:163` shortcut points to this phase). Tauri `launch()` throws "ainda não está nesta versão" (`ui/src/backend/tauri.ts:266`). Nothing writes into the data dir yet.

**Data on this machine (read-only check, 2026-12-10):** main server is `oblyviumvulkan` (MC 26.3, Fabric 0.20.1). Its modules are: Fabric ×1, VersionManifest ×1, Library ×6, FabricMod ×25, File ×25. All URLs are on `launcher.oblyvium.com.br/releases/<n>/...`. One module has no `MD5`: `servers.dat`. Installed JDK: `<data>/runtime/x64/jdk-25.0.4.1+1`.

## Paths (recap from fase2 brief + this phase)

- `<data>` = `settings.launcher.dataDirectory`, default `%APPDATA%\.OblyviumLauncher`.
- `common` = `<data>/common`. `instances` = `<data>/instances`. `runtime` = `<data>/runtime/<process.arch>` (helios `JavaGuard.js:726-727`, e.g. `runtime/x64`).
- Instance root of a profile (`profiles.js:34-40`): `padrao` → `<instances>`; any other profile → `<instances>/.perfis/<profileId>`. gameDir = `<instanceRoot>/<serverId>`.
- Launcher dir `%APPDATA%\Oblyvium Launcher`: `distribution.json` (or `distribution_dev.json` in dev mode), `vac-ticket.json`, `conteudo.log`.

## 1. From Jogar to the download

**UI** `ui/src/store/launcher.ts`:
- `launchGame` (369). It first runs the Vulkan and memory checks, then `checkForUpdateNow`. Then it adds a task `"<name> · arquivos do jogo"` with kind `game` (427) and calls `backend().launch(h)` (435).
- `onProgress({phase, percent})` (440): sets `launch.progress = percent`. If `phase === 'java'`, the task title becomes `Java` with detail `t('Baixando Java')`. Any other phase updates the game task (until the first log line).
- `onStatus(text)`: sets `launch.status` and the task detail.
- `askDownloadJava({major})` (494): confirm dialog "Instalar Java {n}?". The body names **Temurin**.
- `verifyFiles` (524): a separate task `"<name> · verificação"`, calling `backend().verifyFiles` (only `onStatus/onProgress/onModsDisabled`).

**Types** `ui/src/backend/types.ts:169`: `LaunchProgress = { phase: 'verify' | 'download' | 'java'; percent: number }`.
- ⚠ The 5.x also sends `phase: 'conteudo'` (`core/conteudo.js:138`) and an extra `files: <invalidCount>` on download (`launchservice.js:339,341`). Neither is in the type. The UI handles `conteudo` like a game phase.

**electron.ts bridge:**
- `launch` (571-604): passes `h` straight through. Only `onStatus` is mapped through `status(text)` (249-255). That function translates `Baixando Java N` and `Instalando o Forge (n/total)` via `t()`, and everything else via `t(text)`.
- `onBlocked` is mapped to `{title,type}`. `onDistro` keeps the refreshed distro. `onExit` stores `lastExit`.
- `verifyFiles` (728) → `LaunchService.verifyOnly`.
- No mapping of progress shapes.

**`core/launchservice.js`** — renderer process, single flight. `busy` (114); `isBusy || isRunning` → returns false.
- `launch` (537):
  - No account → LaunchError "Entre em uma conta antes de jogar.".
  - `abort = new AbortController()`.
  - `distro0 = DistroAPI.getDistribution()` (cached, not refreshed) → `ensureJava(serv0, getSelectedConfigKey)` (555). Java comes **before** the file check.
  - `prepareFiles(h)` (560) → `Conteudo.sincronizarRede` then `Conteudo.sincronizar` (562-563).
  - `AuthManager.validateSelected` → `loadModLoaderVersionJson` + `MojangIndexProcessor.getVersionJson` (570-571; refetches the manifest and rewrites the version json) → VAC ticket → ProcessBuilder. That last part is Fase 4.
- `prepareFiles` (289-368):
  1. Status `landing.dlAsync.loadingServerInfo`. Then `DistroAPI.refreshDistributionOrFallback()` and `DistroSync.syncDistribution(distro)` (**⚠ config.json write + server-folder migration, §6**). On failure: LaunchError `fatalError` / `unableToLoadDistributionIndex`.
  2. `serv = distro.getServerById(selectedServer)`. `profile = getSelected`, `gameDir`, `configKey`.
  3. `new SettingsSafeRepair(common, ProfileManager.getInstanceRoot(profile.id), launcherDir, serverId, devMode)` (308). **The "instanceDirectory" given to helios is the profile's instance root**, so File modules land in `<instanceRoot>/<serverId>/…` = gameDir.
  4. `spawnReceiver()` (315). ⚠ **Child process:** `child_process.fork(require.resolve('../repairreceiver'), ['FullRepairReceiver'], {stdio:'pipe'})` (58-71). Its stdout/stderr go to `logger.debug('[repair] …')`.
  5. `receiverGone`: on child `error`/`close` → reject `File check process exited with code N.` (317-321).
  6. Status `validatingFileIntegrity`. Race `repair.verifyFiles(p => onProgress({phase:'verify', percent:p}))` vs receiverGone vs cancel (328). Then `onProgress({verify,100})`. Error → LaunchError `errorDuringFileVerificationTitle`, desc `motivo(err)` = `err.displayable || err.message`.
  7. If `invalid > 0`: status `downloadingFiles`. Race `repair.download(p => {setProgressBar(p/100); onProgress({phase:'download', percent:p, files:invalid})})`, then `{download,100}`. Error → `errorDuringFileDownloadTitle`. `finally setProgressBar(-1)`.
  8. `finally repair.destroyReceiver()` (disconnect → the child exits 0).
  9. `ContentManager.disableModsOnVersionChange(gameDir, mcVersion)` (359). **⚠ It writes `<gameDir>/.versao-minecraft`.** It disables the profile's own enabled mods (renames to `.disabled`) when the version changed → `onModsDisabled`.
  10. `disableBlockedContent` (263) — Modrinth blocklist → `onBlocked`. **⚠ It renames files.**
- `verifyOnly` (388): `prepareFiles` only. No Java, no Conteudo.
- `stop()` (147): abort + `activeRepair.childProcess.kill()` + kill game procs. **⚠ Killing the child mid-download leaves partial files at their final path (helios writes in place, §2).**

**Status strings** (Portuguese values in `app/assets/lang/en_US.toml`):
- loadingServerInfo "Carregando informações do servidor.."
- validatingFileIntegrity "Validando integridade dos arquivos.."
- downloadingFiles "Baixando arquivos.."
- preparingToLaunch "Preparando para iniciar.."
- systemScan.checking "Verificando informações do sistema.."
- launch.pleaseWait "Aguarde.."
- javaDownloadPrepare "Preparando Download do Java.."
- extractingJava "Extraindo Java"
- javaInstalled "Java Instalado!"
- javaDownloadCorruptedError "O JDK baixado possui hash inválido, o arquivo pode estar corrompido."
- findJdkFailure "Falha ao encontrar uma distribuição OpenJDK."
- Conteudo adds "Baixando o conteúdo do Oblyvium" / "Baixando as texturas do Oblyvium". Java download: `Baixando Java ${major}` (`launchservice.js:218`).

**Transmitter ↔ receiver protocol** (`helios/dl/AssetGaurdTransmitter.js`, `receivers/FullRepairReceiver.js`, `receivers/ReceiverExecutor.js`):
- Parent sends `{action:'validate', commonDirectory, instanceDirectory, launcherDirectory, serverId, devMode}` (Transmitter 85-92). The child replies `validateProgress{percent}` ×N, then `validateComplete{invalidCount}`.
- Parent sends `{action:'download'}`. The child replies `downloadProgress{percent}` (integer, sent only when it changes), then `downloadComplete`.
- Any throw → `{response:'error', displayable}` (Executor 43), then `process.exit(1)` (50). The parent disconnects and rejects with the message.
- The child reads the distribution **from disk only** (`getDistributionLocalLoadOnly`, Receiver 60-62). The parent must refresh and write it first.
- Verify percent = `trunc(completedStages / 5 * 100)`: Mojang has 4 stages, distribution has 1. So it only steps 20/40/60/80/100 (Receiver 71-83).
- Download percent = `trunc(receivedBytes / Σ asset.size * 100)` (Receiver 92-103). A missing `size` makes it NaN.
- The child is a Node-ism. **The Rust port needs no process — run it as a task with a progress channel.**

## 2. helios-core dl

### MojangIndexProcessor (`helios/dl/mojang/MojangIndexProcessor.js`)
Constants (19-21):
- `VERSION_MANIFEST_ENDPOINT = https://piston-meta.mojang.com/mc/game/version_manifest_v2.json`
- `ASSET_RESOURCE_ENDPOINT = https://resources.download.minecraft.net`
- `LAUNCHER_JSON_ENDPOINT` (unused here)

The got client is `responseType:'json'` with no custom timeout or retry.

- `init` (60-64): manifest → version json → asset index.
- `loadVersionManifest` (129-137): GET the manifest. Any error → `null` (logged), so it works offline.
- `loadVersionJson` (78-100):
  - With a manifest: find `versions[].id === mcVersion`. Missing → `AssetGuardError 'Invalid version: X.'`. Otherwise `loadContentWithRemoteFallback(info.url, <common>/versions/<v>/<v>.json, sha1)`.
  - Without a manifest: read the local file. Missing → `Unable to load version manifest and X json index does not exist locally.`
- `loadAssetIndex` (70-77): `<common>/assets/indexes/<assetIndex.id>.json`, checked against `assetIndex.sha1`. A null result → `Failed to download <id> asset index.`
- `loadContentWithRemoteFallback` (101-128):
  - If the file exists and its sha1 matches, parse and return it.
  - Otherwise GET and **⚠ write `JSON.stringify(res.body)` (122)** — re-serialised, not the raw bytes. A download error returns `null`.
  - **⚠ Consequence, verified on this machine:** local `versions/26.3/26.3.json` has sha1 `8d89dc04…`, while the manifest says `d435b2ab…`. Local `assets/indexes/34.json` is 571 490 bytes, the remote is 597 235. Neither ever matches, so **5.x re-downloads and rewrites both on every launch** (mtime = today). Decide for the port: write the raw bytes (they then validate). The parity check must compare these two files against Mojang's sha1, not against the 5.x bytes.
- `validate` has 4 stages (141-161): assets, libraries, client, log config. It returns `{assets, libraries, client, misc}`.
  - **Assets** (165-184): for each `objects` entry, `path = <common>/assets/objects/<h[0:2]>/<h>`, `url = <ASSET_RESOURCE_ENDPOINT>/<h[0:2]>/<h>`, sha1 check.
  - **Libraries** (185-217): `isLibraryCompatible(rules, natives)`:
    - `MojangUtils.js:21-43`: no rules → natives null or has the current OS key.
    - With rules: the **first** rule that has both `action` and `os` decides — `allow` → `os.name === mojangOS`, `disallow` → `!==`. No such rule → true. `os.arch` and `versionRange` are ignored. mojangOS is `windows`/`osx`/`linux`.
    - Without natives: `downloads.artifact`. With natives: `downloads.classifiers[natives[os].replace('${arch}', process.arch.replace('x',''))]` (197).
    - Path `<common>/libraries/<artifact.path>`, sha1 check.
    - MC 26.3 has **no `natives` field**: natives are separate libraries with `rules:[{allow, os:{name}}]`. So on Windows both `natives-windows` and any `natives-windows-arm64` entries are downloaded.
  - **Client** (218-233): `<common>/versions/<id>/<id>.jar`, checked against `downloads.client.sha1`.
  - **Log config** (234-249): `<common>/assets/log_configs/<logging.client.file.id>` (26.3: `client-1.21.2.xml`), sha1 check.
- `postDownload`: no-op. Legacy virtual/resources asset copying is **not** in helios.

### DistributionIndexProcessor (`helios/dl/distribution/DistributionIndexProcessor.js`)
- `validate` (32-43) → `validateModules(server.modules)` (47-64). It walks **every** module and submodule recursively, **including optional or disabled ones** (no `required` / `modConfigurations` filter). **Parity requires downloading optional mods too.**
- Check: `validateLocalFile(getPath(), 'md5', artifact.MD5)`. The asset is `{id, hash:MD5, algo:md5, size:artifact.size, url:artifact.url, path}`.
- Local path, `common/distribution/DistributionFactory.js:188-212`:
  - `VersionManifest` → `<common>/versions/<id>/<id>.json`.
  - Otherwise `rel = artifact.path ?? mavenPath(group,artifact,version,classifier,ext)`, placed by type:
    - `Library, Forge, ForgeHosted, Fabric, LiteLoader` → `<common>/libraries/<rel>`
    - `ForgeMod, LiteMod` → `<common>/modstore/<rel>`
    - `FabricMod` → `<common>/mods/fabric/<rel>`
    - `File` and default → `<instanceDir>/<serverId>/<rel>` = gameDir.
  - ⚠ There is no `..` guard on `artifact.path`. The Rust port should reject escapes (trust boundary: remote JSON).
- `postDownload` (44-46) = `loadModLoaderVersionJson` (65-91):
  - Picks the first module of type ForgeHosted, Forge or Fabric.
  - Fabric (or FG3: MC ≥ 1.13): reads the `VersionManifest` submodule JSON. No write.
  - Older Forge: unzips `version.json` from the forge jar and **⚠ writes `<common>/versions/<data.id>/<data.id>.json`** (`writeJson`).
  - No loader → `'No mod loader found!'`.

### Validation rule (`helios/common/util/FileUtils.js:34-46`, `validateLocalFile`)
- Missing file → invalid.
- **`hash == null` → valid if it exists** (existence only; applies to `servers.dat`, which has no MD5).
- Otherwise a streamed hash of the whole file, compared case-sensitively with `===` to the expected hex.
- **Size is never checked.** A hash error is logged and the file counts as invalid.

### Download queue (`helios/dl/DownloadEngine.js`)
- `downloadQueue` (51-66): `fastq.promise(downloadFile, 15)` — **concurrency 15**. Progress is aggregated from got `downloadProgress.transferred` per asset.
- `downloadFile` (67-121):
  - `ensureDir(dirname)`, then `got.stream(url)` piped into **`createWriteStream(path)` — writes straight to the final path, no temp file, no rename** (85-90).
  - `MAX_RETRIES = 10` (69), with a `sleep(1000)` between tries (108). It only retries `RequestError` named `'RequestError'` (no response) or `ReadError ECONNRESET` (`retryableError`, 122-130).
  - HTTP errors (404/5xx) and timeouts are **not** retried → rethrow → the receiver exits.
  - No custom timeout (got defaults).
- **After download** (Receiver 104-111): `received !== asset.size` only logs a warning. It then re-hashes and on mismatch logs `Hashes do not match, X may be corrupted.` and **continues**. Nothing is re-downloaded and no error is raised. The bad file is caught by the next launch's validate.
- ⚠ The Rust port should verify the hash before rename. Same files result, safer.

## 3. "Preserve the player's settings" (`app/assets/js/repairreceiver.js`, 75 lines)

It runs inside the child. It monkey-patches `DistributionIndexProcessor.prototype.validate` (58-70), then requires helios' `ReceiverExecutor.js` (72-75).
- `PLAYER_SETTINGS` (14-19) = `options.txt`, `optionsof.txt`, `optionsshaders.txt`, `servers.dat`. These are **exact relative paths** (the gameDir root only).
- `PACK_BRANDING` (21) = `config/fancymenu/`, `config/drippyloadingscreen/`.
- `isPlayerSetting(rel)` (23-26): turn `\` into `/`. Then `PLAYER_SETTINGS.has(p) || (p.startsWith('config/') && !PACK_BRANDING.some(prefix))`.
- `settingsPaths` (48-56): the absolute `getPath()` of every **`File`** module (recursive) whose `artifact.path` is a player setting.
- Patched `validate`: from helios' invalid list, **drop** an entry if its path is in `keep` **and** `isHealthySetting(path)`.
  - So a player setting is downloaded only when it is missing or unhealthy, never because its hash differs.
  - Branding and everything else still follows the MD5 rule.
- `isHealthySetting(file)` (28-46):
  - Unreadable → false. Length 0 → false.
  - `.dat` → true (binary NBT).
  - Contains a byte `0x00` → false (zero-filled after a full disk).
  - `.json` → must `JSON.parse` after stripping a UTF-8 BOM, else false (`.json5` is not parsed).
  - Otherwise true.
- Related (not the repair): `Profiles.copySettingsFiles` (`profiles.js:157-166`) copies `options.txt`, `optionsof.txt`, `optionsshaders.txt` and the `config` dir when a profile is created with `copyFrom`. `copyGameDir` skips `logs` and `crash-reports`.

## 4. Custom download code outside helios

**`core/baixador.js` (144 lines)** — generic downloader. **It is not used for the server pack.** Users: Java download (`launchservice.js:219`), user instances (`core/instalador.js:143,255`), mrpack (`mrpack.js:105`), adições (`adicoes.js:187`).
- `isValid(file, sha1, size)` (29-42):
  - Must be a regular file.
  - If `sha1` is given → sha1 hex matches (lowercased).
  - Else if `size` is given → size equals.
  - Else → size > 0.
- `downloadAll(items, {signal, onProgress, concurrency=12})` (91-144):
  - Dedupe by `path`.
  - Verify with a pool of 24, reporting `{phase:'verify', percent}` every 50 files.
  - Download the missing ones with a pool of `concurrency`. Progress `{phase:'download', percent, files}` is throttled to 150 ms, and percent is null if sizes are unknown.
  - Up to **3 attempts** per file. Cancel is never retried.
  - Returns the count downloaded.
- `fetchOne` (55-89):
  - Write to **`<path>.part`**, hashing while streaming. Headers: `user-agent: OblyviumRP/OblyviumLauncher`.
  - Timeouts (62): lookup 10 s, connect 15 s, secureConnect 15 s, response 30 s, socket 60 s. Got's own `retry: 0`.
  - On error: remove `.part` and roll the progress back.
  - sha1 mismatch → remove `.part`, throw `Arquivo corrompido: <name>`.
  - Then `fs.move(.part → path, overwrite)`.
- `Cancelado` (8-14, `err.cancelled = true`). `checkSignal` throws when aborted.

**`core/conteudo.js` (207 lines)** — Oblyvium signed content, run on every `launch` after `prepareFiles`. **⚠ It writes under gameDir.**
- `BASE = https://launcher.oblyvium.com.br/conteudo/` (9).
- Ed25519 SPKI-DER public keys: `CHAVES` ×2 (10-13) for manifests, `CHAVES_REDE` ×1 (14-16) for the network pack. `assinaturaConfere` (25): base64 signature, any key matches.
- `baixar` (54): got buffer, `timeout.request 120000`, `retry.limit 2`, header `cache-control: no-cache`.
- `sincronizarRede(gameDir)` (172-205):
  - GET `rede/atual.txt` and `rede/atual.txt.sig`; the signature must match `CHAVES_REDE`.
  - Parse `lerRede` (149): first line `oblyvium-rede 1`, then lines `pack <sha256> <size>` (exactly one) and `cobre <sha1>` (many).
  - If `<gameDir>/oblyvium/conteudo/rede/principal.zip` sha256 ≠ pack: GET `rede/<sha256>.zip`, check sha256, write `.tmp`, then move.
  - Always rewrite `cobre.txt` (hashes joined with `\n`, plus a trailing `\n`).
  - List or signature failure → return false and the game still opens. A hash mismatch on the zip → **throws**.
- `sincronizar(gameDir)` (78-147):
  - GET `em-uso.txt`: lines matching `^[0-9a-f]{64}$`. Failure → return false.
  - For each hash: reuse the local `<gameDir>/oblyvium/manifestos/<h>.manifesto` and `.sig` if present, else GET `manifestos/<h>.manifesto` and `.sig`. Require `sha256(data) === h` and a valid signature, else skip it. Rewrite both files.
  - Manifest format `lerManifesto` (37): line 0 `oblyvium-manifesto 1`; lines 1-3 skipped; then `arquivo <sha256> <size> <path…>`.
  - Missing store files are those not at `<gameDir>/oblyvium/loja/<h[0:2]>/<h>` (**existence only**). GET `loja/<h[0:2]>/<h>` with 12 workers, check sha256, then `.tmp` → move.
  - Progress `{phase:'conteudo'}`.
  - Finally write `<gameDir>/oblyvium/em-uso.txt` (the accepted hashes, `\n` + trailing `\n`).
- `registrar` (65) appends to `<launcherDir>/conteudo.log`.

**`core/instalador.js` + `core/metamodrinth.js`** — user modpack instances (Fase 4/5 scope, but they **share `common/`**):
- `LIBRARIES_URL https://libraries.minecraft.net/`. Meta comes from `https://launcher-meta.modrinth.com` and is cached in `<common>/instancias-meta`.
- Writes `<common>/libraries`, `<common>/assets/{indexes,objects,virtual}`, `<common>/versions/<id>/<id>.jar`, and the `<common>/versions/<id>/.processado` marker after the Forge processors.
- `javaMajor(version) = version.javaVersion.majorVersion || 8` (247).

## 5. Java

**Which version:**
- `serv.effectiveJavaOptions` comes from the fase2 brief §2, with `javadefaults.apply` (`javadefaults.js:37-48`) on top: MC major ≥ 26 and no explicit `javaOptions` → `{supported:'>=25.x', suggestedMajor:25}`. Already ported: `distro/java.rs:95-118`.
- Main server 26.3 has no `javaOptions`, so Java 25 is required. `distribution` → TEMURIN (non-mac).

**`ensureJava(serv, configKey)`** (`launchservice.js:184-210`):
1. `current = javaConfig[configKey].executable`. If `isManagedJava(current)` (inside `<data>/runtime/`, `configmanager.js:682`): status `pleaseWait`, then `validateSelectedJvm(ensureJavaDirIsRoot(current), supported)`. OK → done.
2. Status `systemScan.checking`. `DirectoryBasedJavaDiscoverer([<data>/runtime/<arch>])` (`JavaGuard.js:480-500`) collects each child dir with `javaExecFromRoot(dir)`.
   - **Only the launcher runtime dir is scanned. System Javas are never used.**
   - `resolveJvmSettings` → `filterApplicableJavaPaths(…, supported)` → `rankApplicableJvms` → first.
   - Found → **⚠ `setJavaExecutable(configKey, exec)` + `ConfigManager.save()`**.
   - A non-managed `current` is overwritten too.
3. Not found → `askDownloadJava({major: suggestedMajor})`. Declined → `launch` returns false. Accepted → `downloadJava` → `fetchJava` → set executable + save.

**Probe** (`JavaGuard.js:53-97`):
- Runs `"<java>" -XshowSettings:properties -version`. `javaw.exe` is swapped for `java.exe`. Stderr is parsed: 4-space `key = value` lines, 8-space continuation lines.
- Filter (111-133):
  - `sun.arch.data.model == 64`.
  - On arm64, `os.arch == 'aarch64'`.
  - Parse `java.version`: `1.x` legacy regex `1.(\d+).(\d+)_(\d+)`, else `(\d+)\.(\d+).(\d+)(?:[+.](\d+))?`.
  - `semver.satisfies("M.m.p", supported)`. ⚠ A bare `25` (no dots) fails to parse.
- Rank (135-160): major, minor, patch descending. On a tie, a path without `jdk` wins.
- `javaExecFromRoot` (336): win `bin/javaw.exe`, mac `Contents/Home/bin/java`, linux `bin/java`.
- `ensureJavaDirIsRoot` (354): cut at `/Contents/Home` (mac) or at `join('/','bin','java')`.

**Source** (`latestOpenJDK`, 197-221): `distribution` null → Corretto on darwin, Adoptium elsewhere. `TEMURIN` → Adoptium. `CORRETTO` → Corretto. Anything else throws.
- **Adoptium** (222-259):
  - GET `https://api.adoptium.net/v3/assets/latest/<major>/hotspot?vendor=eclipse`.
  - Pick the entry with `version.major==major && binary.os==(windows|mac|linux) && image_type=='jdk' && architecture==(aarch64|x64)`.
  - Returns `{url: package.link, size: package.size, id/name: package.name, hash: package.checksum, algo: sha256, path: <runtime>/<arch>/<package.name>}`.
  - None found, or an error → null → LaunchError `findJdkFailure`.
- **Corretto** (260-306):
  - `https://corretto.aws/downloads/latest/amazon-corretto-<major>-<x64|aarch64>-<windows|macos|linux>-jdk.<zip|tar.gz>`.
  - HEAD for size; MD5 from `…/latest_checksum/…`.

**`fetchJava(major, distribution)`** (`launchservice.js:212-241`):
- Status `javaDownloadPrepare`. Then `Baixador.downloadAll([{url, path, size}], {concurrency:1})`. There is **no sha1, so the skip check is by size**. Progress → `{phase:'java', percent}` + taskbar progress.
- Then `validateLocalFile(path, algo, hash)`. Mismatch → LaunchError `javaDownloadCorruptedError`.
  - ⚠ The bad archive stays. It has the right size, so the next try skips downloading and fails again. Delete it in the port.
- Status `extractingJava`, taskbar `setProgressBar(2)` (indeterminate).
- `extractJdk(path)` (`JavaGuard.js:307-329`):
  - **zip:** the exec is `javaExecFromRoot(dirname(archive)/<first entry name>)`. Extract into `dirname(archive)` (= `runtime/<arch>`), then **⚠ delete the archive**. Extraction errors are only logged (`FileUtils.js:60-81`).
  - **tar.gz:** the first header's top dir. Gunzip + tar into the same dir, then unlink.
- Result on this machine: `runtime/x64/jdk-25.0.4.1+1/bin/javaw.exe`. Status `javaInstalled`.
- User instances use `javaForInstance` (249): `inst.javaPath`, else a scan with `"<major>.x"`, else `fetchJava(major, undefined)`.

## 6. Folder writes left over from phase 2

**Server-id migration** — the full spec is in the fase2 brief §8 (`servermigration.js:60-127`). Summary:
- `VERSIONED = /^(.+)-(\d+(?:\.\d+)*)$/`, `VERSION_FILE = '.versao-minecraft'`.
- For each fixed id: skip if `<inst>/<id>/.versao-minecraft` exists or the id has non-padrao profiles.
- Pick the newest `<id>-<ver>` (with at least one profile game dir on disk). **⚠ It renames:**
  - an existing `<inst>/<id>` → `nextFree('<inst>/<id>.antes-da-migracao')` (then `-2`, `-3`…);
  - each profile's `…/<id>-<ver>` → `…/<id>`.
- It renames config keys in `javaConfig`, `gameConfig`, `modConfigurations` and `profiles`, plus `selectedServer`.
- It writes `.versao-minecraft` = the old version (flag `wx`).
- On a rename error it rolls back in reverse and rethrows. The `migrateServerIds` wrapper (`configmanager.js:306-317`) logs and retries on the next load; it saves only when something moved.
- Called from `preloader.js:35` (boot) and `distrosync.syncDistribution` (`core/distrosync.js:212-213`, every refresh, including inside `prepareFiles`).
- Rust `distro/sync.rs` currently skips it on purpose (fase2a plan line 26).

**Profile trash** (`profilemanager.js:130-151`):
- Guards: not `padrao`; the profile exists; `dirname(resolve(root)) === resolve(<inst>/.perfis)` and `basename(root) === profileId`, else throw `Refusing to trash <root>: not a profile folder`.
- If the folder exists: IPC `TRASH_ITEM` → `shell.trashItem(root)` (`index.js:201-212`, the OS recycle bin). `!res.result` → throw `res.error` **before** touching the config.
- Then `removeProfile` + `removeProfileConfig` + save. Rust has only the config half (`config/profiles.rs:163-179`).
- Other trash users in electron.ts (later phases):
  - `removeContent` (774): trash, else `ContentManager.remove`;
  - `removeInstance` (1203): trash, else `fs.remove`;
  - `removeWorld` (1226): trash, else error.

## 7. Must not break

**Shared in `common/`** (used by every server, every profile and user instances):
- `libraries/`, `assets/objects|indexes|log_configs|virtual`, `versions/<id>/` (Mojang json/jar, loader VersionManifest json, Forge `.processado`), `mods/fabric/`, `modstore/`, `instancias-meta/`.
- Never delete or clean anything in `common/`. Write only files you validated. Another server can need a file that this server's index does not list.
- Files are shared by path, so a file that is mid-write is visible to others. Use temp + rename.

**Player-edited in gameDir** (`<instanceRoot>/<serverId>/`):
- The §3 list (`options*.txt`, `servers.dat`, `config/**` except branding): download only when missing or unhealthy.
- Anything **not** listed in the distribution is never touched by the repair: `mods/` added by the player, `saves/`, `resourcepacks/`, `shaderpacks/`, `screenshots/`, `logs/`, `crash-reports/`, `.versao-minecraft`, `oblyvium/`.
- Pack-listed non-setting Files (e.g. `resourcepacks/x.zip`, `config/fancymenu/**`) **are** overwritten when the MD5 differs. This is intended.

**Other data-dir layout to keep:**
- `.perfis/<id>/` per profile; `instances/<id>.antes-da-migracao*`; `instancias/` (user modpacks).
- `runtime/<arch>/<jdk dir>`: `javaConfig.*.executable` points inside it, and `isManagedJava` depends on the `runtime/` prefix.

**Config writes during this flow:** `javaConfig[key].executable` (ensureJava), the migration keys, and `syncDistribution` (`modConfigurations`, java settings).

## 8. Existing tests (the Rust spec)

No tests exist for helios dl, baixador, launchservice or the Java download. Those need new Rust tests (see the split).

- `test/repairreceiver.test.js`:
  - `isPlayerSetting cobre as configs do jogador e deixa de fora a arte do pack` (14)
  - `reparo não sobrescreve configs que o jogador já tem, mas baixa as que faltam e o resto do pack` (25) — expects invalid = `iris, menu, pack`
  - `config vazia, zerada ou com JSON quebrado volta do pack` (54)
  - (71, the executor path — Node-only, drop it)
- `test/conteudo.test.js` (6, 13, 20, 28): manifest parse; foreign-key signature fails; rede list parse; rede signature only with the rede key.
- `test/servermigration.test.js` (22, 57, 66, 77): newest version moved with profiles/Java/configs/selected server; no-op when the fixed id has a 5.x folder or the panel still uses versioned ids; old-launcher folder kept aside; a version with no folder on disk is skipped.
- `test/contentmanager.test.js` (165, 174): version change disables profile mods once; first time (no `.versao-minecraft`) leaves them as they are and writes the file.
- `test/profiles.test.js`:
  - copySettingsFiles (153, 167), copyGameDir (175, 191);
  - removeProfile (138, 148) — already ported config-side.
- `test/javadefaults.test.js` (9-38): already ported (`distro/java.rs:168,178`).

## Proposed split

Common harness:
- Freeze one `distribution.json` (copy the current one into dev mode as `distribution_dev.json`) so 5.x and Rust see the same release.
- Produce the 5.x reference by running **Verificar arquivos**, then Jogar up to the Java prompt, with `dataDirectory` pointed at an empty dir.
- A script lists `relpath → sha256` for `common/`, `instances/` and `runtime/`, and diffs the two trees.
- Exclusions:
  - `versions/<mc>/<mc>.json` and `assets/indexes/<id>.json`: 5.x re-serialises them (§2). Check them against Mojang's sha1 instead.
  - `runtime/` jdk version: Adoptium "latest" can move. Compare the file list only when both runs pick the same release.

**3a — engine + Mojang (writes `common/` only)**
- A Rust downloader with:
  - concurrency 15 (helios) for the pack;
  - temp + rename;
  - hash check before rename (sha1/md5/sha256);
  - helios retry semantics (10× on no-response/ECONNRESET, 1 s gap), Baixador timeouts, cancel token;
  - progress events with the `LaunchProgress` shape.
- The Mojang index: manifest → version json → asset index → assets/libraries (helios rules logic, exactly)/client/log config.
- Tests:
  - unit tests for rules/natives selection, validate (missing/hash-null/mismatch), path layout;
  - a local HTTP test server (`testserver.rs` exists) for retry, cancel and a corrupt payload.
- **Parity:** a clean `common/` for MC 26.3 equals the 5.x `common/` minus the pack modules (`libraries` from Mojang, `assets`, `versions/26.3`, `log_configs`).

**3b — distribution pack + player settings + Oblyvium content (writes gameDir)**
- Add `artifact {url, MD5, size, path}` to `distro::Module`.
- Local-path resolution by type. Reject `..` in paths.
- MD5 validate of every module, optional ones included.
- The `isPlayerSetting`/`isHealthySetting` filter.
- Loader VersionManifest (+ Forge version.json extract, if any server still uses Forge).
- `conteudo` rede + loja (Ed25519).
- `.versao-minecraft` + `disableModsOnVersionChange`.
- Ports of `repairreceiver.test.js`, `conteudo.test.js` and the contentmanager version-change tests.
- **Parity:** the clean install of `oblyviumvulkan` default profile — the whole `common/` + `instances/oblyviumvulkan/` equals 5.x hash for hash (with the exclusions above). Second run: an edited `options.txt` and `config/sodium-options.json` survive, and a zero-filled one is restored.

**3c — Java + folder moves**
- Discovery in `runtime/<arch>` (probe `-XshowSettings:properties`, filter/rank as helios).
- Adoptium (Temurin) / Corretto lookup, download (size-skip + sha256), zip/tar.gz extract + delete the archive (and delete a corrupt archive).
- `javaConfig` executable write; the `askDownloadJava` flow; `phase:'java'` progress.
- The server-id migration (port `servermigration.test.js` as-is) and the profile trash (`trash` crate; port the guard + "trash before config" order).
- **Parity:**
  - on a clean data dir the Rust port installs Java 25 as `runtime/x64/jdk-25.*/bin/javaw.exe` with the same file list as 5.x for the same Adoptium release, and `javaConfig.oblyviumvulkan.executable` is set;
  - a data dir with a `oblyvium-26.2` fixture migrates exactly like the 5.x tests;
  - deleting a profile moves `.perfis/<id>` to the recycle bin.

**Phase exit:** 3a+3b+3c on an empty data dir → the main server's clean install matches the 5.x reference hash for hash (the 2 Mojang JSONs checked against Mojang's sha1).
