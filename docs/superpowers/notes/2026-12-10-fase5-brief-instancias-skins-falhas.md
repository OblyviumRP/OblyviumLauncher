# Fase 5 — levantamento: instâncias, skins e relatórios de falha (5.4.2)

# Brief: player instances, skins and crash reports (Electron → Rust)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. Source of truth: `origin/main` (package.json `5.4.2`). Line numbers below are from `origin/main`. Files read: `app/assets/js/instancias.js` (208), `core/instalador.js` (398), `core/metamodrinth.js` (140), `mrpack.js` (237), `core/skins.js` (235), `crashreport.js` (489), `core/launchservice.js` (747, the `launchInstance` part), `index.js` (GPU and trash IPC), `ui/src/backend/electron.ts` (1577) and `types.ts`. Last 5.x commits touching these modules: `e78c2b8` (2026-12-06, failure card + report), `6b0d791` (update-failure report), `95175b3` (2026-12-04, player modpacks in any version).

**Corrections to what the spec assumes:**
- **A player instance is not launched by `processbuilder.js`.** `launchInstance` (`launchservice.js:629-735`) builds the command with `Instalador.buildArgs` (`instalador.js:345-398`), a separate, much simpler algorithm: Mojang-style rules (with arch, OS version and features), no VAC, no ticket, no mod lists, no Forge "universal" handling, no signed content, no Discord game presence. The spec's module map puts instances under `launch` next to `processbuilder`; in practice it is its own builder.
- **The current Rust `launch::build` cannot build a player-instance command.** `launch::Inputs` (`crates/launcher-core/src/launch/mod.rs:24-47`) needs a distro `Server`, a `javaConfig[key].maxRAM` (`mod.rs:103-106`), a mod configuration (`mod.rs:179`) and a Java inside the managed runtime (`mod.rs:197`). The golden cases (`tests/golden/casos/`: `fabric-26.3-microsoft`, `fabric-26.3-offline-perfil`, `forge-1.20.1`, `forge-1.7.10`) are all distro servers generated from `ProcessBuilder` (`tests/golden/gerar.cjs:1,65,113`). **No golden exists for `Instalador.buildArgs`.**
- **Version metadata comes from Modrinth, not Mojang.** Vanilla, Fabric and Forge JSONs come from `https://launcher-meta.modrinth.com` (`metamodrinth.js:5`). Those JSONs use Modrinth's format: a `${modrinth.gameVersion}` placeholder, `downloadable:false`, `include_in_classpath:false`, maven `url` without `downloads`, arch-suffixed OS names (`windows-arm64`). Rust `mojang::rules` copies helios semantics and ignores arch/OS version (`mojang/rules.rs:1-3`), so it is **wrong for instances**. Rust `mojang::index::load_version` reads Mojang's manifest; instances need their own resolver.
- **Player instances get no automatic crash report.** `prepareCrashReport` returns `null` when `lastExit.instance` is set (`electron.ts:610`), and the boot-time `pendingHsErr` scans only `<data>/instances` (`electron.ts:658`, `configmanager.js:295-297`), never `<data>/instancias`. For instances, only the manual "send log" report (`prepareLogReport`) and the launch-failure report work.
- **Skins do not need the asset protocol.** Library skins travel as `data:image/png;base64,…` (`electron.ts:389-415`), and `uploadSkin` takes a data URL. The current skin and the capes are remote `textures.minecraft.net` URLs used directly as CSS backgrounds (`ui/src/pages/skins.tsx:78-79,285`).
- **`pickImage` returns a `file://` URL of a file outside the data folder** (`electron.ts:1123`). With the spec's asset scope ("limited to the data folder"), the preview in the create dialog would not load. Either widen the scope for that one path or return a data URL.
- **Two pieces of state live in the renderer's `localStorage`, not in `config.json`:** the selected instance `oblyvium.instancia` (`electron.ts:77,97-103,118-126`) and the report cooldown and sent-log hashes `oblyvium.relatorios` (`electron.ts:78-96`). The Tauri webview has another origin, so both start empty. The Rust snapshot has to own them, or the reset has to be accepted.
- **Java for instances differs from servers:** an instance's `javaPath` is used as-is, without probing, even outside the runtime folder (`launchservice.js:249-252`). When no managed Java fits, it is **downloaded without asking** (`fetchJava` directly, `launchservice.js:260`; `askDownloadJava` is never called). The Rust `java` module doc says "o Java do sistema nunca é usado" (`java/mod.rs:1-2`), which holds for servers only.
- **5.x has no tests at all for `instancias.js`, `instalador.js`, `metamodrinth.js` or `mrpack.js`.** The only "spec tests" in this half are skins (7), crash report (17) and launch failure (1).

## Paths and constants

- `dataDir` = `ConfigManager.getDataDirectory()` (default `%APPDATA%\.OblyviumLauncher`). `commonDir = <data>/common` (`configmanager.js:285-287`), shared with the official servers (helios).
- `launcherDir` = Electron `userData` = `%APPDATA%\Oblyvium Launcher` (`configmanager.js:15`). The Tauri build uses `Oblyvium Launcher Tauri` or `OBLYVIUM_CONFIG_DIR` (`src-tauri/src/main.rs:16-21`).
- **Instances** (`instancias.js`):
  - root `<data>/instancias` (19-21); one folder per id, `inst-` plus 8 lowercase hex (`ID_PATTERN`, 5; `newId` uses `crypto.randomBytes(4)`, 103-105);
  - `<id>/instancia.json` (META, 9);
  - `<id>/icone-<Date.now()><ext>` (157);
  - `<id>/jogo/` = the game dir (30-32);
  - temporary `<root>/.baixando/<versionId>.mrpack` for Modrinth installs (`mrpack.js:210`). It is not an id, so `list` ignores it.
  - `.icone-tmp<ext>` inside the instance folder while an icon buffer is saved (167-175).
- **Instance metadata cache**: `<common>/instancias-meta/<mc>-<loader>-<loaderVersion|base>.json` (`metamodrinth.js:110`).
- **Forge processors marker**: `<common>/versions/<version.id>/.processado` (`instalador.js:183`). ⚠ Its existence alone skips all processors, even if their outputs were deleted.
- **Client jar**: `<common>/versions/<version.id>/<version.id>.jar` (`instalador.js:95-97`). After a merge, `version.id` is the **loader** id, so the vanilla client jar is stored again under each loader version's folder.
- Asset index `<common>/assets/indexes/<id>.json`; objects `<common>/assets/objects/xx/<hash>`; log config `<common>/assets/log_configs/<file.id>`; libraries `<common>/libraries/<maven path>`.
- Legacy assets: `<gameDir>/resources` if `map_to_resources`, `<common>/assets/virtual/<id>` if `virtual` (`instalador.js:103-111`). They are copied only when missing (156-167).
- Natives: `<os.tmpdir()>/WCNatives/<32 hex>` (`launchservice.js:676`), removed when the process closes (698-700). This is the same shape as Rust `launch::natives_dir` (`launch/mod.rs:169-174`).
- **Skins library**: `<data>/skins/library.json` plus `<id>.png`. The id is 12 hex (`randomBytes(6)`). `MAX_LIBRARY = 60`, `MAX_SKIN_BYTES = 256 KiB` (`skins.js:12-14,131-133,185-186`).
- **Crash files** (in `launcherDir`): `launcher.log` (rotated to `launcher.log.1` when over 1 MiB, `crashreport.js:447-469`), `crash-visto` (ms timestamp, 351, 384-399), `atualizacao-pendente.json` and `atualizacao.log[.1]` (401-403, written by `index.js:16-17,116`).
- Game-side files read by reports: `<gameDir>/crash-reports/*`, `<gameDir>/hs_err_pid<N>.log` or `<os.tmpdir()>/hs_err_pid<N>.log`, `<gameDir>/travamentos/travamento-<digits->.txt`, `<gameDir>/logs/latest.log`.

## 1. Instance store (`instancias.js`)

**Record (`normalize`, 43-66)**, as written to `instancia.json` with 2-space JSON via `.tmp` + move (68-73):
- `id`;
- `name`: trimmed, 1-40 chars, otherwise `'Modpack'`;
- `icon`: kept only if it is a plain basename with an extension in `.png .jpg .jpeg .webp .gif`, otherwise `null`;
- `mcVersion`: `String(raw ?? '')`, **no validation**;
- `loader`: one of `vanilla|fabric|forge`, otherwise `vanilla`;
- `loaderVersion`: always `null` for vanilla;
- `created`: ISO string, or now;
- `lastPlayed`: ISO or `null`;
- `playTimeMs`: >0 or 0;
- `ramMb`, `width`, `height`: rounded positive numbers or `null`;
- `jvmArgs`: a string or `''`;
- `javaPath`: a non-empty string or `null`;
- `fullscreen`: `=== true`;
- `source`: any object or `null`. Shapes in use: `{kind:'mrpack', name, versionId}` and `{kind:'modrinth', projectId, versionId, name, version}`.

**Behaviours**
- `get(id)`: `null` for a bad id or for any read/parse error (75-84).
- `list` (86-101): ids only, in readdir order, bad records skipped. Sorted by `String(lastPlayed ?? created)` descending with `localeCompare` (ISO strings).
- `create` (107-123): `'Nome inválido'` or `'Versão inválida'` (empty mcVersion). A new id is retried until the folder does not exist. It creates `jogo/`, then writes meta.
- `update(id, patch)` (125-142): copies only `EDITABLE` keys (10: name, mcVersion, loader, loaderVersion, ramMb, jvmArgs, javaPath, width, height, fullscreen, lastPlayed, playTimeMs, source), then normalizes. A name given but invalid → `'Nome inválido'`. Missing → `'Instância não encontrada: <id>'`.
- `setIcon(id, src)` (144-165): ext check → `ICON_FORMAT` `'Formato de imagem não aceito'`; size >5 MiB → `ICON_SIZE` `'Imagem grande demais'`. Copies to `icone-<ms><ext>`, deletes the old icon (errors ignored), writes meta. **Only the extension is checked, never the content.**
- `clearIcon` (177-185): removes the file and sets `icon:null`. A missing instance returns `null` silently.
- `duplicate` (187-208):
  - `create` with name `` `${name} (cópia)`.slice(0,40) ``, the same mc/loader/loaderVersion/source;
  - copies `jogo/` except the top-level `logs` and `crash-reports`;
  - copies the icon file under the **same file name**;
  - `update` with ramMb/jvmArgs/javaPath/width/height/fullscreen;
  - then rewrites meta with `icon`. `created` is new; `lastPlayed` and `playTimeMs` are not copied.

## 2. Version metadata (`core/metamodrinth.js`)

**HTTP** (9-27): got, `user-agent: OblyviumRP/OblyviumLauncher` (no version), `responseType json`, `timeout: 20000` (whole request), `retry: 2` (got defaults: GET only, on network errors and 408/413/429/500/502/503/504/521/522/524, ~1 s/2 s backoff). In-memory cache **of the promise** for 10 min per URL; a rejected promise is dropped from the cache.
- GET `https://launcher-meta.modrinth.com/minecraft/v0/manifest.json`.
- GET `…/<loader>/v0/manifest.json` (`fabric`, `forge`).
- GET `entry.url` from the manifest (the version JSON) and `loader.url` from the loader manifest. **No host check** on these URLs.

**Functions**
- `gameVersions` → `[{id, type, releaseTime}]` in manifest order (37-40).
- `supportedGameVersions(loader)` (42-48): `null` for vanilla; Fabric = every `gameVersions[].id` except the placeholder `${modrinth.gameVersion}`; Forge = only entries with `loaders.length > 0`.
- `loaderVersions(loader, mc)` (50-57): `[]` for vanilla. **Fabric reads the placeholder entry, so the same list is returned for every Minecraft version.** Forge reads the entry for `mc`. Result `[{id, stable, url}]`.
- `defaultLoaderVersion` (59-62): the first `stable`, else the first, else `null`.
- `mavenPath(coord)` (64-68): `g:a:v[:c][@ext]` → `g/…/a/v/a-v[-c].ext`, default `jar`.
- `merge(base, lj)` (75-107):
  - libraries = loader libs first, then base, de-duplicated by `group:artifact[:classifier]` + `JSON.stringify(rules)`;
  - a lib with `include_in_classpath === false` is keyed by its full name;
  - `arguments` are concatenated (base first) when either side has them;
  - `id`, `mainClass` and `minecraftArguments` come from the loader when present;
  - `inheritsFrom = base.id`, `data` and `processors` from the loader.
- `resolve(common, {mcVersion, loader, loaderVersion})` (109-140):
  - mc not in the manifest → `NO_VERSION` `'Versão <mc> não existe'`;
  - loader version not listed → `NO_LOADER` `'<loader> <lv> não existe para <mc>'`;
  - the loader JSON is stringified, `${modrinth.gameVersion}` is replaced by mc, then it is parsed again;
  - the result is saved to the cache file (errors ignored);
  - **any other error falls back to the cache file if it exists** (offline play).

## 3. Install and command (`core/instalador.js`)

**Rules** (14-62), **not helios semantics:**
- `osName()` = `windows|osx|linux` plus `-arm64` / `-arm32` on ARM.
- `rule.os.name` must equal `osName()`.
- `rule.os.arch` (`x86` ↔ `ia32`).
- `rule.os.version`: a regex against `os.release()`; an invalid regex → no match.
- `rule.features`: `Boolean(features[k]) === Boolean(v)`.
- `allowed`: an empty list or no list → allowed; otherwise the **last matching rule wins** (`ok = action==='allow'`); no match → false.

**`install({commonDir, gameDir, version, javaExec, signal, onStatus, onProgress})`** (251-260):
1. `onStatus('Conferindo os arquivos do jogo')`.
2. Asset index through `Baixador.downloadAll` (sha1 + size from `version.assetIndex`) (141-145).
3. `collect` (113-139), for each library allowed without features and not `downloadable === false`:
   - native classifier: `natives[osName] ?? natives[baseOs]`, with `${arch}` → `32|64`; `downloads.classifiers[c]` or the maven path; URL default `lib.url ?? https://libraries.minecraft.net/`;
   - then the artifact, unless the lib only has natives. Missing `downloads` → maven path plus `lib.url ?? LIBRARIES_URL`; sha1/size only when given.
   - Then the client jar (`downloads.client`) and the log config (`logging.client.file`).
   - Then every asset object: `https://resources.download.minecraft.net/xx/<hash>`, sha1 = hash.
4. `Baixador.downloadAll(items)` (concurrency 12, 3 tries, `.part`, sha1; see the fase3 download brief §4). A file with no sha1 is valid if its size matches, or if it is non-empty.
5. Copy legacy assets (156-167).
6. **Forge processors** (179-245):
   - Skipped if there are no `processors` or the marker exists.
   - `data` = `SIDE=client`, `MINECRAFT_JAR` (the client jar path above), `MINECRAFT_VERSION = inheritsFrom ?? id`, `ROOT=common`, `LIBRARY_DIR`, plus `version.data[k].client ?? data[k]`. A value `[coord]` → library path; `'literal'` → the literal.
   - Only processors whose `sides` is absent or includes `client`.
   - For each: `onStatus('Instalando o Forge (n/total)')`, classpath = `[lib(jar), ...classpath.map(lib)]` joined with `;` or `:`. Args: `{KEY}` is replaced from `data` (unknown keys stay literal); a whole arg `[coord]` → library path.
   - Main class from the jar's `META-INF/MANIFEST.MF` `Main-Class:`. None → throws `'Sem Main-Class em <jar>'`.
   - Run: `spawn(javaExec, ['-cp', cp, main, ...args], {cwd: commonDir})`, **with the instance's Java**. The last 4000 chars of stdout+stderr are kept. Abort kills the process → `Cancelado`. Exit ≠0 → `'Processador do Forge falhou (<code>): <last 5 lines joined by " | ">'`.
   - **Outputs/SHA1 declared by processors are not checked.**
   - Write the marker (ISO date).

**`buildArgs`** (345-398). Its side effect: natives are extracted here (262-302).
- Natives target: if any jvm arg string contains `${natives_directory}/java`, it creates `java/ jna/ lwjgl/ netty/` and extracts into `java/`; otherwise into the root.
- Extraction: for each allowed lib, either the legacy native jar (with `extract.exclude`, default `META-INF/`) or a "new-style" native (`name` part 2 contains `natives` or the classifier starts with `natives-`).
- Only entries ending in `.dll|.so|.dylib|.jnilib` (case-insensitive) are taken, flattened to their basename. Excluded: directories, entries matching `exclude`, `*.git|*.sha1`. A missing jar is skipped silently.
- Classpath (304-320): allowed libs, minus `include_in_classpath === false` and natives-only libs, de-duplicated by path, then the client jar last.
- Variables (349-372):
  - `auth_player_name = displayName`, `auth_uuid`, `auth_access_token = auth_session = accessToken`;
  - `user_type = msa` (microsoft) or `legacy`;
  - `user_properties = '{}'`, `clientid = clientToken ?? ''`, `auth_xuid = xuid ?? '0'`;
  - `launcher_name = 'oblyvium-launcher'`, `launcher_version`;
  - `resolution_width/height`, `natives_directory` (the root, not `java/`);
  - `classpath`, `classpath_separator`, `library_directory`;
  - `game_assets` (legacy dir or `assets`), `assets_index_name = assetIndex.id ?? assets`, `version_type = type ?? 'release'`.
  - Unknown `${x}` stays literal.
- Features: only `has_custom_resolution = !fullscreen`.
- Order: `-Xmx<ram>M`, `-Xms<min(ram,1024)>M`, then `splitArgs(jvmArgs)` (the player's extra args; `"…"` and `'…'` quotes are kept together), then the version JVM args (or legacy `-Djava.library.path=${natives_directory} -cp ${classpath}`), then the log arg (`logging.client.argument` with `${path}`), then `mainClass`, then the game args.
- Legacy JSON (`minecraftArguments`): when not fullscreen, `--width ${resolution_width} --height ${resolution_height}` is appended. `--fullscreen` is appended whenever fullscreen is on (modern and legacy).
- `javaMajor(version)` = `javaVersion.majorVersion || 8` (247-249).

## 4. Launch of a player instance (`launchservice.js:629-735`)

1. Busy or running → `false`. No account → `LaunchError('Erro Durante o Lançamento', 'Entre em uma conta antes de jogar.')`.
2. Missing instance → `'Modpack não encontrado'` / `'Este modpack foi apagado.'`.
3. `ensureDir(gameDir)`, then status `'Carregando a versão do Minecraft'` and `Meta.resolve`. Any error → `'Versão indisponível'` / `'Não foi possível baixar as informações desta versão. Verifique a conexão e tente de novo.'`.
4. Java (`javaForInstance`, 249-261):
   - `inst.javaPath` is used as-is;
   - otherwise status `'Verificando informações do sistema..'`, a scan of `<data>/runtime/<arch>` with range `` `${major}.x` ``, ranked;
   - otherwise `fetchJava(major)` **without asking**. Statuses: `javaDownloadPrepare`, `Baixando Java <n>`, progress `phase:'java'`.
5. `Instalador.install(...)`. A non-cancel error → `'Não foi possível instalar'` / `motivo(err)` (the raw message, e.g. the processor text).
6. Status `'Preparando para iniciar..'`. `AuthManager.validateSelected()` false → `'Erro Durante o Lançamento'` / `'A sessão da conta expirou. Entre de novo com a Microsoft para jogar.'`.
7. `ramMb = inst.ramMb ?? round((globalMaxRAM ?? 4) * 1024)`; width/height = the instance's, else the global game settings; `clientToken = ConfigManager.getClientToken()`.
8. Status `'Iniciando o jogo..'`, `spawn(javaExec, args, {cwd: gameDir, detached: true})` and `unref`. **No stdin, no env filtering, no ticket.** Then `lastPlayed = now` (errors ignored).
9. `watchGame` (460-526), with `INSTANCE_LAUNCH_REGEX` (419) and `xmlLogs: true`:
   - The instance log config makes log4j print XML to stdout. `log4jXmlReader` (421-458) turns `<log4j:Event timestamp level thread>` plus the `CDATA` message into `[HH:MM:SS] [thread/LEVEL]: msg`, with the time in `pt-BR`, 24 h, local.
   - The start regex also matches `Setting user: …`, `Backend library: …`, `LWJGL Version: …` and `Forge Mod Loader version … loading`, and it is tested **without the `^\[.+\]: ` anchor**.
   - On close: if it started, `playTimeMs += now - startedAt`.
   - `onExit({code, started, crashReport, stoppedByPlayer, gameDir, startedAt, accessToken, configKey: null, serverId: id, instance: true})`.
10. Cancel → returns `false`. Any other error → `LaunchError(failureTitle, motivo(err))`.

`electron.ts:571-587` wraps every error with `failed('Falha ao abrir o jogo', id, err, 'Não foi possível abrir o jogo')`. This records `lastFailure` and appends to `launcher.log` (see §7).

**Rust reuse for this flow:**
- `launch::game::spawn` (`launch/game.rs:225-273`) almost fits. It needs (a) a per-spawn start regex (`LAUNCHED` is fixed, `game.rs:15-17`) and (b) a log4j-XML line reader. It already removes `JAVA_TOOL_OPTIONS` & co. (harmless, a small improvement), writes `stdin` (pass `""`) and finds the crash report.
- Also reusable: `launch::natives_dir`, `download::engine::download_all` (note: an `Asset` with `hash: None` means "just exists", while Baixador checks size), `mojang::index::load_asset_index` (same `assets/indexes` path; check that it verifies the sha1), `java::find` (range `"<major>.x"`; check that `probe::applicable` accepts it) and `java::install::install` (it takes `server.java` today; it needs a major-only entry point).
- `play.rs` is servers only (header comment at `src-tauri/src/play.rs:1-2`).

## 5. Modpacks (`mrpack.js`)

**Constants** (10-14):
- `ALLOWED_HOSTS = cdn.modrinth.com, github.com, raw.githubusercontent.com, gitlab.com` (exact hostname; **the protocol is not checked**, so `http:` passes);
- loaders `fabric-loader→fabric`, `forge→forge`;
- unsupported `neoforge→NeoForge`, `quilt-loader→Quilt`;
- `EXPORT_DIRS = mods resourcepacks shaderpacks config defaultconfigs kubejs scripts`;
- `CONTENT_DIRS = mods resourcepacks shaderpacks`.

**`safeJoin(root, rel)`** (25-35): backslashes become `/`. It rejects empty, a leading `/`, a drive letter, any `..` or **empty segment** (`a//b`, trailing `/`), then checks that the result stays under root. Error `BAD_PATH` `'Caminho inválido no modpack: <rel>'`.

**`readIndex`** (37-47): no `modrinth.index.json`, `game !== 'minecraft'` or no `dependencies.minecraft` → `NOT_MRPACK`. ⚠ Bad JSON throws a raw `SyntaxError`, and a non-zip file throws AdmZip's English message; both reach the player as the raw text.

**`describeIndex`** (54-69): `UNSUPPORTED_LOADER` with `data.loader` (`'Modpack de <X>'`). Result `{name ?? 'Modpack', versionId ?? null, mcVersion, loader, loaderVersion, files: count}`.

**`importFile(dataDir, file, {signal, onStatus, onProgress, name, source, iconBuffer, iconExt})`** (71-121):
1. **The instance is created first**, with `name.slice(0,40)` and source `{kind:'mrpack', name, versionId}` by default. mcVersion and loaderVersion are taken from the pack **without checking them against Modrinth meta**.
2. The icon buffer, if given (errors ignored).
3. `onStatus('Baixando os arquivos do modpack')`. For each file:
   - `env.client === 'unsupported'` → skipped;
   - the first URL in `downloads` with an allowed host, else `BAD_URL` `'Download fora dos sites permitidos: <path>'` (the whole import fails);
   - dest = `safeJoin(gameDir, path)`, **sha1 only** (sha512 ignored), size = `fileSize`.
4. `Baixador.downloadAll`.
5. `onStatus('Copiando as configurações do modpack')`. All non-directory entries under `overrides/`, then `client-overrides/` (so client overrides win), written with `safeJoin` + `outputFile` (they overwrite downloaded files). `server-overrides/` is ignored. **No size or count limit** (zip bomb).
6. On any error **the whole instance folder is removed**, then the error is rethrown.

**`exportFile(dataDir, id, dest, {versionId='1.0.0', summary=''})`** (144-190):
- Walks `EXPORT_DIRS` recursively, dropping `*.disabled` and `*.part`. ⚠ `options.txt`, `saves/` and anything else outside those dirs is not exported.
- "Content" = files directly inside `mods|resourcepacks|shaderpacks` (depth 2). These are identified through `Modrinth.identifyFiles` (sha1 → **POST `https://api.modrinth.com/v2/version_files`** `{hashes, algorithm:'sha1'}`, modrinth.js UA with the version, 15 s, retry 1; see the Modrinth brief). If that fails, everything goes to overrides.
- An identified file becomes an index entry: `{path, hashes:{sha1, sha512}, env:{client:'required', server: mods/ ? 'required' : 'unsupported'}, downloads:[url], fileSize}`. A file is identified only if the version has a file with the **same file name**.
- Everything else → `overrides/<rel>`.
- Index `{formatVersion:1, game:'minecraft', versionId, name, summary, files, dependencies:{minecraft, fabric-loader|forge}}`, pretty-printed with 2 spaces. The zip is built **in memory** (AdmZip, deflate). Returns `{files, overrides}`; the contract only returns the path.

**`installFromModrinth(dataDir, projectId, h)`** (192-237):
- `Modrinth.getProject(projectId)`; `project_type !== 'modpack'` → `NOT_MODPACK`.
- `modpackVersion`: **GET `https://api.modrinth.com/v2/project/<id>/version`**, UA `OblyviumRP/OblyviumLauncher` (no version), 15 s, retry 1. Keep versions whose loaders include fabric/forge/minecraft; take the first `release`, else the first. None → `UNSUPPORTED_LOADER` `'Modpack sem versão para Fabric, Forge ou vanilla.'` with `{loader:'NeoForge/Quilt'}`.
- The file is `primary`, else the first. `onStatus('Baixando <title>')` (raw title; `electron.ts:1146` skips `t()` for it). `Modrinth.downloadChecked(url, tmp, 'sha512', …)`: `.part`, per-phase timeouts, `HASH_MISMATCH`.
- Icon: **`got(project.icon_url, {timeout:15000})`, with no host check**. ext from the URL path if allowed, else `.png`. Errors → no icon.
- Then `importFile` with `name = project.title` and source `{kind:'modrinth', projectId, versionId, name, version: version_number}`. The tmp file is always removed.

## 6. Skins (`core/skins.js`)

**HTTP** (`call`, 54-72). It uses the global `fetch`, which, since the module is required inside the renderer, is presumably Chromium's fetch (browser UA and CORS; haven't verified). **No timeout, no retry, no user-agent of our own.** Every call sends `Authorization: Bearer <Minecraft access token>`.
- `GET https://api.minecraftservices.com/minecraft/profile`
- `POST …/profile/skins`, multipart: field `variant` (`slim|classic`), then field `file` (`skin.png`, `image/png`).
- `DELETE …/profile/skins/active`
- `PUT …/profile/capes/active`, body `{"capeId":"…"}`, `Content-Type: application/json`.
- `DELETE …/profile/capes/active` when the cape id is `null`.
- `GET https://textures.minecraft.net/…` (`downloadTexture`, 107-127): the URL must parse, be http/https, and have hostname **exactly** `textures.minecraft.net`, else `BAD_URL`. `http:` is upgraded to `https:`. No auth header. The bytes are validated as a skin.

**Errors** (codes in `skins.js`; the text the player sees comes from `SKIN_MESSAGES`, `electron.ts:310-321`):

| Code | Player text (`SKIN_MESSAGES`) |
|---|---|
| fetch throws → `NETWORK` | `'Sem conexão com os servidores do Minecraft.'` (downloadTexture has its own `'Sem conexão para baixar a skin.'`, but the UI shows the table text) |
| 401 → `UNAUTHORIZED` | `'A sessão expirou. Entre de novo na conta.'` |
| 429 → `RATE_LIMITED` | `'Muitas trocas seguidas. Tente de novo em alguns minutos.'` |
| other non-2xx → `HTTP` | `'Os servidores do Minecraft recusaram o pedido.'` (core text has the status; the UI drops it) |
| `TOO_LARGE` (>256 KiB) | `'O arquivo é grande demais para uma skin.'` |
| `NOT_PNG` | `'Escolha um arquivo .png.'` |
| `BAD_SIZE` | `'A skin precisa ter 64×64 pixels.'` (core adds `(este arquivo tem W×H)`; dropped) |
| `BAD_URL` | `'Endereço de textura inválido.'` |
| `NOT_FOUND` | `'Skin não encontrada na biblioteca.'` |
| `LIBRARY_FULL` | `'A biblioteca aceita até 60 skins.'` |

- An empty body → `null` → summary `{id:null, name:null, skin:null, capes:[]}`. A non-JSON body → raw `SyntaxError` text.

**Validation** (`pngSize`/`validateSkin`, 26-46): size ≤ 256 KiB; the 8-byte PNG signature + `IHDR` at bytes 12-15; width/height = big-endian u32 at 16/20. Valid sizes are 64×64 or 64×32. **No CRC check and no decode.**

**Summary** (74-82): the active skin = the first with `state === 'ACTIVE'`, `variant` lowercased to `slim`, else `classic`. `capes[] = {id, alias, url, active: state==='ACTIVE'}`. URLs are returned as given (Mojang sends `http://textures…`). ⚠ In Tauri on macOS/Linux the page origin is a custom scheme, so `http://` CSS backgrounds may be blocked as mixed content (haven't verified). Consider upgrading to `https` in the summary.

**Library** (129-218):
- `readLibrary` keeps array entries with string `id` and `file`; any error → `[]`.
- `writeLibrary` writes `.tmp` + move.
- `cleanName`: drops control chars, trims, max 32 chars, fallback `'Skin'`.
- `addToLibrary`: validates; **if the sha1 already exists, it returns the existing entry unchanged** (name/variant not updated). If full → `LIBRARY_FULL`. Writes `<id>.png`, then the entry `{id, name, variant, file, hash(sha1), addedAt ISO}`.
- `updateLibraryEntry`: name and/or variant.
- `removeFromLibrary`: a missing id is a no-op; it rewrites the list, then deletes the file (errors ignored).
- `readLibrarySkin` uses `path.basename(entry.file)`.

**Contract glue** (`electron.ts:402-415,1353-1434`):
- `mcToken()`: the account must be `microsoft`, else `UserError('Skins indisponíveis', 'Skins só podem ser trocadas em contas Microsoft.')`. Then `AuthManager.validateSelected()` (refresh); false → `('Sessão expirada', 'Entre de novo na conta Microsoft para trocar a skin.')`.
- `skinProfile` → title `'Skins indisponíveis'`.
- `uploadSkin(dataUrl, variant)`: must match `^data:image/png;base64,`, else `('Skin inválida', 'Escolha um arquivo .png.')`. Title `'Não foi possível aplicar a skin'`.
- `resetSkin` → `'Não foi possível voltar à skin padrão'`. `setCape` → `'Não foi possível trocar a capa'`.
- `skinLibrary`: maps each entry to a data URL; **an entry whose PNG is missing is silently left out of the result but stays in `library.json`** and still counts toward the 60.
- `addSkinFromFile`: open dialog titled `'Escolha uma skin (.png 64×64)'` (not translated), filter `png`. name = `basename(file, '.png')` (case-sensitive, so `X.PNG` keeps its extension), variant `classic`. Cancel → `null`. Title `'Não foi possível adicionar a skin'`.
- `addSkinFromCurrent(name)`: profile → `null` if there is no active skin → `downloadTexture` → add with the profile's variant. Title `'Não foi possível salvar a skin'`.
- `renameLibrarySkin` / `removeLibrarySkin`: **no try/catch**, so a raw `SkinError` (not a `UserError`) can reach the UI.
- `applyLibrarySkin(id, variant)`: reads the PNG, **saves the new variant to the library before uploading** (kept even if the upload fails), then uploads. Title `'Não foi possível aplicar a skin'`.

**Tests (`test/skins.test.js`)**
1. `validateSkin` accepts 64×64 and 64×32; 128×128 → `BAD_SIZE`; `'não é png'` → `NOT_PNG`. Fixture: a real minimal PNG built in the test (IHDR+IDAT+IEND with CRC); port the builder.
2. Library: adding `'  Cavaleiro  '` / `SLIM` → name `Cavaleiro`, variant `slim`. Adding the same bytes again → the same id. Rename to `Mago` → read back the name and width 64. Remove → the list is empty.
3. `getProfile`: the active skin `{url:'http://textures.minecraft.net/texture/1', variant:'slim'}`; capes `[{id:'c1', alias:'Migrator', url:…/2, active:false}]`; header `Authorization: 'Bearer tok'`.
4. `uploadSkin`: method `POST`, form field `variant === 'slim'`. A 10×10 image → `BAD_SIZE` **before any request** (call count stays 1).
5. `setCape('c1')` → `PUT` with body `{capeId:'c1'}`; `setCape(null)` → `DELETE`.
6. 401 → `UNAUTHORIZED`, 429 → `RATE_LIMITED`, a throwing fetch → `NETWORK`.
7. `downloadTexture('https://evil.test/a.png')` → `BAD_URL`.

## 7. Crash and failure reports (`crashreport.js`)

**Endpoint and send** (10, 335-348):
- **POST** `CRASH_URL` = env `OBLYVIUM_CRASH_URL` or `https://api.oblyvium.com.br/api/launcher/crash`.
- Header `user-agent: OblyviumRP/OblyviumLauncher/<version>`. **No auth, no key.** JSON body, `timeout 30000`, `retry 0`.
- Body (`electron.ts:690`): `{nick: account.displayName ?? 'desconhecido', serverId, exitCode: draft.code, description (free text), system, files, launcherVersion}`.
- Error → the server's `body.error.message` if it is a string, else `'Não foi possível enviar o relatório. Confira a internet e tente de novo.'`, wrapped as `UserError('Relatório não enviado', msg)`.

**Personal data that leaves the machine** (only after the player clicks Enviar):
- nick and free text;
- the OS string `os.version() os.release() (arch)`, total RAM, max RAM;
- GPU names, vendors and drivers;
- the first-level mod list from the log;
- the files: crash report and `hs_err` (up to 500 000 chars each), the vigia hang file, the last 1500 lines of `latest.log`, Windows Application events 1000/1001/1002 that mention `java(w).exe`, and `conexao.txt` (the server's resolved IPs, TCP timings, status ping, site reachability). For a launch failure, `falha.txt` + the `launcher.log` tail; for an update failure, `atualizacao.txt` + the `atualizacao.log[.1]` tails.

**Redaction** (`redactor`, 19-37), in this order:
1. each secret string of ≥8 chars, everywhere. The secrets are only the selected/exiting account's access token, which lives in `config.json` `authenticationDatabase`;
2. `--accessToken <x>`;
3. whole lines `USERNAME=`, `USERPROFILE=`, `HOMEPATH=`, `USERDOMAIN*=`, `COMPUTERNAME=`, `LOGONSERVER=`, `ONEDRIVE*=` → `[oculto]`;
4. the home dir (both slash forms, case-insensitive) → `%USERPROFILE%`;
5. `\Users\<username>` on any drive → `[oculto]`.

**Not redacted:** the player's UUID, xuid and clientId (they appear in `hs_err` `java_command`), other players' chat lines in `latest.log`, IPs in logs, a secret shorter than 8 chars. ⚠ This is an LGPD point for the port; keep parity, but flag it for a decision.

**Collect** (`collect`, 288-333). Files, in this order:
1. the crash report given (no age filter);
2. the newest `hs_err_pid\d+.log` in gameDir newer than `startedAt-2s`, else the newest in `tmpDir` whose text matches `/KnotClient|net\.minecraft/`;
3. the newest `travamentos/travamento-[\d-]+.txt` since start;
4. `latest.log` if modified since start → `tailLines`;
5. `eventos-windows.txt` if `eventos(startedAt)` returns text.
- Each file goes through `redact`, then `head` (500 000 chars + `\n[... cortado ...]`). The log goes through `tailLines`.
- `system.java` = the first `Java Version: …` or `# JRE version: …` in the crash/hs_err texts (160 chars), else `'desconhecido'`.
- `maxRamMb` = `ramMb('6G'|'3072M')`, otherwise 0.
- `mods` = the lines after `Loading N mods:` that match `^\t- (.+)` (200 chars each, max 500), stopping at the first line that does not start with a tab + whitespace.

**`foldRepeats`/`tailLines`** (43-66):
- Consecutive lines equal after stripping a leading `[hh:mm:ss] ` are folded into `[... linha repetida mais N vezes ...]`. Empty lines never fold.
- Then the last 1500 lines, prefixed with `[... início cortado ...]\n` when cut, and the last 500 000 chars.
- Input is split on `\r?\n` and output is joined with `\n`.

**Windows events** (149-184):
- PowerShell `-NoProfile -NonInteractive -Command`, `timeout 20000`, hidden window, 4 MiB buffer.
- `Get-WinEvent` on Application, Id 1000/1001/1002, over the last `min(1440, ceil((now - (since ?? now-1h))/60000)+2)` minutes. Output: compressed JSON with `hora` (ISO `o`), `id`, `fonte`, `texto`.
- `textoEventos`: accepts an object or an array, keeps texts matching `\bjavaw?\.exe\b` (case-insensitive), max 8. Each is `[hora] fonte (id)\ntexto\n`, joined with `\n`. Off Windows → `null` and nothing runs.
- The Rust `memory.rs:177` `powershell()` helper already matches this.

**Connection drops** (186-208):
- `DROP_LINE = ^\[(hh:mm:ss)\] \[…/WARN\]: Client disconnected with reason: (.*)$`.
- Ignored reasons: `Server closed|Server is restarting|Proxy shutting down|not whitelisted|banned|banid|Entre pelo Oblyvium Launcher` (case-insensitive).
- Result `[hh:mm:ss] <reason trimmed, 300 chars>`, the last 50.
- `dropFile` = `Description: Queda do servidor\n<lines>\n`.
- `sessionDrops` reads `latest.log` only if its mtime ≥ startedAt-2s.

**Network check** (210-286), official servers only:
- If the port is 25565, SRV `_minecraft._tcp.<host>` through the system DNS, falling back to `1.1.1.1` and `8.8.8.8` (timeout 2 s, 1 try); the lowest `priority` wins.
- DNS `lookup(all)`.
- 4 sequential TCP connects (1.5 s each).
- The Minecraft status ping (protocol 47), capped at 5 s.
- `HEAD https://api.oblyvium.com.br` (4 s, no retry, HTTP errors are not failures). TCP, ping and HEAD run in parallel.
- Output text is pinned by the test (below). Rust has `status::ping` and SRV via hickory (`status.rs:36,87`).

**When each report is offered** (`electron.ts`; UI calls at `ui/src/store/launcher.ts:162,483-491,574-582,611`):
- **`prepareCrashReport`** (608-638), called after an exit:
  - `null` if there is no exit, the code is `null`, **or it is an instance**;
  - code 0 with no drops → `null`; code 0 with drops → a drop report (Windows events skipped);
  - otherwise `collect` with `secrets:[exit.accessToken]`, plus `conexao.txt` when the distro server has a hostname, plus `queda.txt` first when there are drops;
  - result `{serverId, code, files, system, drops?}`.
- **`prepareLaunchFailureReport`** (639-647): consumes `lastFailure`, set by `failed()` for launch and verify errors (`electron.ts:332-337`, called at 585, 602, 732). Result `{serverId, code:-3, failure:{title, message}}` with `falha.txt` (`Description: <contexto>\n<titulo>: <mensagem>\nEm <ISO>\n\n<detalhe>\n`, redacted) + the `launcher.log` tail. `detalheDoErro` = up to 5 `stack` entries along `.cause`, joined with `\nCausa: `.
- **`pendingCrashReport`** (648-670), at boot:
  - First the update failure: `atualizacao-pendente.json` `{de, para, em}`. If the current version equals `para` and less than 5 min passed → delete the marker and go on; else report `code:-2, serverId:'launcher', update:{from, to}`, files `atualizacao.txt` (`Description: Falha na atualização do launcher\n…`) + log tails.
  - Otherwise the hs_err: the newest `hs_err` in `<data>/instances/*` and `<data>/instances/.perfis/*/*` with mtime > `max(crash-visto, now-24h)`. `collect` from `mtime-60s`, `code:-1`, `serverId` = the folder name. ⚠ `maxRam` uses `getMaxRAM(serverId)` (the default profile's key) even when the hs_err came from a profile folder.
- **`dismissCrashReport`** (671-674): deletes the update marker and writes `crash-visto = now`. The UI calls it on close (except manual) and after every send.
- **`prepareLogReport(serverId, profileId)`** (699-724), the manual "send the log" (works for instances):
  - no `latest.log` → `('Sem log para enviar', 'Abra o jogo uma vez com este modpack para gerar o log.')`;
  - the sha1 of the log is in the sent list → `('Log já enviado', 'Este log já foi enviado para a staff. Abra o jogo de novo para gerar um log novo.')`;
  - less than 10 min since the last send → `('Aguarde para enviar de novo', 'Você enviou um relatório há pouco. Tente de novo em {min} min.')`;
  - `collect` from `logMtime - 3h`; code = the last exit code for that server, else 0; `manual:true, logHash`.
- **`sendCrashReport`** (687-698): send; when `logHash` is set, it saves `{last: now, hashes: [...].slice(-50)}` to `localStorage`.

**`launcher.log`** (`registrarFalha`, 458-469): if over 1 MiB, rename to `.1` (overwrite) and append `[ISO] contexto (serverId): titulo: mensagem\ndetalhe\n\n`. Errors are swallowed.

**Tests (`test/crashreport.test.js`, 17)**
1. The redactor with secret `eyJsecretToken123`, home `C:\Users\Fulano`, user `Fulano`:
   - the token is gone, `--accessToken [oculto]`;
   - `%USERPROFILE%\AppData` and `%USERPROFILE%/Desktop` (from `c:/users/fulano`, so case-insensitive);
   - `D:\Users\[oculto]\x`, `USERNAME=[oculto]`;
   - the line `Fulano entrou no jogo` is **unchanged**.
2. `modsFromLog`: only the first-level `\t- ` lines (`fabric-api 0.130.0`, `java 25`, `sodium 0.7.0`); `'nada'` → `[]`.
3. `ramMb('6G')=6144`, `'3072M'=3072`, `null=0`. `javaFrom` with `\tJava Version: 25.0.1, Eclipse Adoptium` → `'25.0.1, Eclipse Adoptium'`; with `# JRE version: OpenJDK (25.0.1+8)` → `'OpenJDK (25.0.1+8)'`; otherwise `'desconhecido'`.
4. `collect` order: `['crash-1.txt','hs_err_pid42.log','latest.log']`. The log starts with `[... início cortado ...]`, ends with `linha 1999`, does not contain `linha 499\n`; java `'25'`; maxRam 4096.
5. hs_err in `tmpDir` only when it mentions KnotClient/net.minecraft: `['hs_err_pid7.log','latest.log']`, then `['latest.log']`.
6. The vigia file: `['travamento-20261128-031500.txt','latest.log']`.
7. `gpusFrom`: NVIDIA kept with its name/driver; `0x1414` Microsoft Basic Render dropped; `{vendorId:0x1002, deviceId:0x73bf}` → `{name:'0x1002:0x73bf', vendor:'AMD', driver:''}`; `null` → `[]`.
8. `pendingHsErr`: among `instances/oblyvium-26.3` (1 h old), `instances/.perfis/pvp/oblyviumvulkan-26.3` (10 min) and `instances/velho` (3 days), it picks `oblyviumvulkan-26.3` / `hs_err_pid2.log`. With seen = now-5min → `null`. `readSeen` with no file → `null`; `writeSeen(1234)` → 1234.
9. Folding: 3000 repeated OOM lines with CRLF → exactly `[causa, first OOM, '[... linha repetida mais 2999 vezes ...]', fim]`; `foldRepeats(['a','a','','','b'])` → `['a','[... linha repetida mais 1 vezes ...]','','','b']`.
10. Windows events: only java lines, a single object is accepted, `'[]'` and `'nada'` → `null`; off Windows the runner is never called.
11. `eventos-windows.txt` is attached only when `eventos` returns text.
12. `dropsFromLog` keeps only `Timed out` and the `EncoderException` line; `null` → `[]`.
13. `dropFile(['[23:40:10] Timed out'])` === `'Description: Queda do servidor\n[23:40:10] Timed out\n'`.
14. `sessionDrops` ignores a log older than the start.
15. `networkCheck` text:
    - `^Teste de rede em … até play.exemplo:25565 (SRV: a.exemplo:25572)\n` (the lowest priority wins);
    - `DNS: 203.0.113.7 (N ms)`;
    - `TCP no proxy: 3/4 conectaram, 40 / 55 / 61 ms\n  falha: ECONNRESET`;
    - `Ping de status do Minecraft: N ms, 12 online, versão Velocity 1.21`;
    - `Site (api.oblyvium.com.br): falhou (ENOTFOUND)`.
16. `tcpConnect` against a real local server: ok, then after close `{ok:false, error:'ECONNREFUSED'}` (Rust: map `ConnectionRefused` to that string).
17. Update failure: same version within 1 min → `null` and the marker is deleted. The old version → `{de, para, em, atual}`. Late → `atual === para`. The report files are `['atualizacao.txt','atualizacao.log']`, the first starting with `Description: Falha na atualização do launcher\n`.


**`test/falha-ao-abrir.test.js`**: an `Error` with a `.cause` EPERM → `registrarFalha` writes `launcher.log` containing `oblyvium-vulkan` and `Causa: Error: EPERM`. `launchFailureReport` → files `['falha.txt','launcher.log']`, `falha.txt` contains `EPERM: operation not permitted`, java `'desconhecido'`. Note: the secret `'segredo'` is 7 chars, so it is **below the 8-char redaction minimum**.

### GPU info

- **Today:** `ipcMain.handle('GPU_INFO')` → `app.getGPUInfo('basic').gpuDevice ?? []` (`index.js:193-199`). This is Chromium's list: `{vendorId, deviceId, active, deviceString, driverVendor, driverVersion}`. `deviceString` is filled on Windows (from DXGI); it is often empty elsewhere, hence the `0xVVVV:0xDDDD` fallback. `gpusFrom` (124-140) drops vendor `0x1414`, takes up to 8, and maps vendor ids (`10de` NVIDIA, `1002`/`1022` AMD, `8086` Intel, `106b` Apple, `5143` Qualcomm, `13b5` ARM).
- **Rust candidates:**
  1. Windows, closest to Chromium: DXGI `CreateDXGIFactory1` → `EnumAdapters1` → `DXGI_ADAPTER_DESC1` (`VendorId`, `DeviceId`, `Description`, skip `DXGI_ADAPTER_FLAG_SOFTWARE`). Driver version through `IDXGIAdapter::CheckInterfaceSupport(IDXGIDevice)`, i.e. the UMD version as `a.b.c.d`, which is what Chromium reports. The `windows` crate 0.62 is already in `Cargo.lock` through Tauri; it needs the `Win32_Graphics_Dxgi` feature as a direct dependency.
  2. Windows, simplest: `Get-CimInstance Win32_VideoController | Select Name, DriverVersion, PNPDeviceID` through the existing `memory.rs` `powershell()` helper, taking `VEN_xxxx&DEV_xxxx` from `PNPDeviceID`. It costs ~1 s, which is fine for a report.
  3. Linux: `/sys/class/drm/card*/device/{vendor,device}` + the `driver` symlink name; no name without `pci.ids`, so the hex fallback is the same as Chromium's.
  4. macOS: `system_profiler SPDisplaysDataType -json`.
  5. Not recommended: WebGL `WEBGL_debug_renderer_info` from the UI (an ANGLE string, no driver version).

## 8. Contract methods (5.x behaviour)

| Method | 5.x (`electron.ts`) | Notes for the port |
|---|---|---|
| `reloadInstances` (1077) | `Instancias.list` into `instCache`; clears the selection if the selected instance is gone (113-116) | errors → `[]` |
| `gameVersions` (1080) | `Meta.gameVersions` → `{id,type}` | error title `'Versões indisponíveis'` |
| `supportedVersions(loader)` (1087) | Set → array, `null` for vanilla | same |
| `loaderVersions(loader, mc)` (1095) | `{id, stable}` | same |
| `createInstance(o)` (1102) | loaderVersion = given ?? `defaultLoaderVersion` (network); `create`; `setIcon(o.iconPath)` errors swallowed; reload | `'Não foi possível criar o modpack'` |
| `pickImage` (1113) | open dialog `t('Escolha uma imagem para o modpack')`, filter `t('Imagem')` png/jpg/jpeg/webp/gif; >5 MiB → `('Imagem grande demais','A imagem precisa ter até 5 MB.')`; returns `{path, url:file URL}` | needs a dialog plugin; the URL is outside the data dir |
| `importMrpack(h, file?)` (1125) | dialog `t('Escolha um modpack (.mrpack)')`, filter `Modrinth`/`mrpack`; cancel → `null`; statuses through `t()`; progress = `percent ?? 0` | `'Não foi possível importar o modpack'` |
| `installModpack(projectId, h)` (1144) | `installFromModrinth`; `Baixando <title>` passes untranslated | `'Não foi possível instalar o modpack'` |
| `exportMrpack(id, versionId)` (1153) | save dialog `t('Exportar modpack')`, default name `<name without <>:"/\|?*>-<versionId>.mrpack`; cancel → `null`; returns the path | `'Não foi possível exportar o modpack'` |
| `instanceSettings(id)` (1168), **sync** | `mapInstanceSettings` (164-180); unknown id → `UserError('Modpack não encontrado','Este modpack foi apagado.')` | from the snapshot |
| `updateInstance(id, patch)` (1171) | if mc/loader/loaderVersion changes while **this** instance is selected and busy/running → `('Jogo aberto','Feche o jogo antes de trocar a versão.')` | `'Não foi possível salvar'` |
| `setInstanceIcon(id, file)` (1182) | `setIcon` + reload | `'Não foi possível trocar a imagem'` |
| `clearInstanceIcon(id)` (1190) | `clearIcon` + reload, no error mapping | |
| `duplicateInstance(id)` (1194) | returns the new id | `'Não foi possível duplicar'` |
| `removeInstance(id)` (1203) | selected + busy/running → `('Jogo aberto','Feche o jogo antes de excluir o modpack.')`; `shell.trashItem(dir)` (`index.js:201-213`); **if the trash fails → `fs.remove` (permanent)**; clears the selection; reload | Rust has the `trash` crate; decide whether to keep the permanent fallback |
| `worlds(id)` (1211) | `jogo/saves/*` directories only; `lastPlayed` = **folder mtime**; `iconUrl` = `file://…/icon.png?v=<mtime>` if present; newest first; any error → `[]` | the icon needs the asset protocol |
| `removeWorld(id, folder)` (1228) | `basename(folder) !== folder` → silent return; trash only; failure → `('Não foi possível excluir o mundo','Feche o jogo e tente de novo.')` | ⚠ `'..'` and `'.'` pass the basename check: `'..'` trashes the whole `jogo/`. Rust must reject them |
| `listFiles(id, rel)` (1234) | `rel` split on `/`, resolved and contained in `jogo/` (else `[]`); `{name, dir, size(0 for dirs), modified}`; dirs first, then `localeCompare`; errors → `[]` | symlinks not handled |
| `openInstancePath(id, rel)` (1251), **sync** | same containment; `ensureDir(jogo)` then `shell.openPath(p)` | ⚠ opening a file runs its default app (`.jar`/`.exe` too) |
| `skinProfile`…`applyLibrarySkin` (1353-1434) | see §6 | |
| `prepareCrashReport` … `prepareLogReport` (608-724) | see §7 | Tauri stubs return `null` today (`ui/src/backend/tauri.ts:330-340`) |

Related methods that these depend on but are not in this list: `servers()` maps instances with `kind:'instance'`, `group:'OpenGL'`, a scene from an id hash, and the icon file URL (141-158, 446-448). `selectServer`, `profiles` and `selectedProfileId` special-case instance ids (452-474). `memoryWarning` uses `inst.ramMb` (677). `listContent` and the other content methods use `instTarget` (160-162). The Rust snapshot must include instances.

**Error mapping quirk** (`instanceError`/`asUserError`, 194-198, 323-330):
- `UNSUPPORTED_LOADER` → `'Modpacks de {loader} ainda não são suportados. Use Fabric, Forge ou vanilla.'`.
- A code in `MRPACK_MESSAGES` (182-192) → its text: `NOT_MRPACK`, `BAD_PATH` `'O modpack tem um caminho de arquivo inválido e foi recusado.'`, `BAD_URL` `'O modpack pede arquivos de sites não permitidos e foi recusado.'`, `NOT_MODPACK`, `ICON_FORMAT` `'Use uma imagem PNG, JPG, WEBP ou GIF.'`, `ICON_SIZE` `'A imagem precisa ter até 5 MB.'`.
- **Any other error carrying a `.code` falls into `modrinthMessage`.** So `NO_VERSION`, `NO_LOADER`, mrpack `NOT_FOUND` and fs errors like `ENOENT` show `'Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.'` or the file-in-use text (`EBUSY/EPERM/EACCES`). An error without a code shows its raw message, else `'Algo deu errado. Tente de novo; se continuar, envie o relatório para a staff.'`.
- Decide whether to keep this quirk; it hides real causes.

## 9. Crates and gaps

- Already direct dependencies of `launcher-core` (`crates/launcher-core/Cargo.toml`): `zip 9` (deflate; mrpack read/write, MANIFEST.MF, natives), `sha1`, `sha2` (sha512 for Modrinth), `ring` (random ids), `trash 5` (instances, worlds), `reqwest 0.13` (`form`, `json`), `hickory-resolver`, `regex`, `serde_json`, `chrono`, `url`.
- **Missing:**
  - a dialog plugin in `src-tauri` (`tauri-plugin-dialog`) for pickImage, importMrpack, exportMrpack and addSkinFromFile;
  - multipart for the skin upload: enabling reqwest's `multipart` feature (adds crates; `mime_guess` is not in the lock), or building the two-part body by hand (about 15 lines, fixed boundary, testable);
  - a GPU source;
  - asset-protocol scope for `<data>/instancias/**` (icons, world icons).
- `UserErr` already exists in `src-tauri/src/commands.rs:224-234`.

## Proposed split (plan tasks)

Rust modules in `crates/launcher-core/src/`:

1. **`instancias/store.rs`**: `instancia.json` read/normalize/write (tmp + rename), ids, `list` sort, `create`/`update`/`set_icon`/`clear_icon`/`duplicate`.
   - New unit tests (5.x has none): normalize defaults, name 1-40, bad icon dropped, sort by lastPlayed ?? created, duplicate skipping `logs`/`crash-reports` and keeping the icon.
2. **`instancias/meta.rs`**: the Modrinth meta client (UA, 20 s, 2 retries, 10-min cache), `game_versions`, `supported`, `loader_versions`, `default_loader_version`, `merge`, `resolve` with the `instancias-meta` cache fallback.
   - Tests with `testserver`: the placeholder substitution, Fabric using the placeholder entry, `NO_VERSION`/`NO_LOADER` not falling back, offline fallback to the cache file, the library merge order and keys.
3. **`instancias/install.rs`**: instalador rules (arch, OS version, features, last match wins), `collect` → `download::Asset`s, assets, legacy copy, Forge processors (spawn with the instance's Java, `{KEY}`/`[coord]`/`'lit'`, Main-Class from the jar, marker, last-5-lines error, cancel kills).
   - Tests: rules table, maven paths, a processor run against a tiny test jar (or a script standing in for Java, as `game.rs` tests do).
4. **`instancias/args.rs`**: `build_args` (natives extraction, classpath, variables, modern/legacy, fullscreen/resolution, `-Xmx/-Xms`, `split_args`).
   - **New golden:** a `gerar-instancias.cjs` that runs `Instalador.buildArgs` from 5.x on fixed Modrinth-meta JSONs (vanilla 1.20.1, Fabric 26.3, Forge 1.20.1, legacy 1.7.10 with `minecraftArguments`, an arm64 rule case), plus Rust comparing them.
5. **`launch::game` extension**: a start regex per spawn (`INSTANCE_LAUNCH_REGEX`, unanchored) and a log4j XML reader. Test them with the XML lines from a real 1.20 log. Plus `java` entry points by major only, and the instance `javaPath` passthrough (decide: keep or restrict to the runtime).
6. **`src-tauri` play for instances**: the `launchInstance` flow and statuses, lastPlayed/playTime updates, the snapshot including instances, the selection persisted on the Rust side (replacing `localStorage oblyvium.instancia`).
7. **`instancias/mrpack.rs`**: `safe_join` (reuse `download::safe_join`, but check it also rejects empty segments and backslash paths like the JS one), `read_index`, `describe`, `import` (create first, delete on error, allowed hosts, sha1, overrides then client-overrides), `export` (dirs, identify via the Modrinth module, in-memory → streaming is fine), `install_from_modrinth`.
   - Tests: zip-slip names, `a//b`, a disallowed host, NeoForge/Quilt rejection, override precedence, rollback on failure, export index shape.
8. **`skins.rs`**: `png_size`, `validate`, the services client (multipart, auth, error codes), `download_texture` host check, the library.
   - Port all 7 skins tests 1:1 (the PNG builder included). Add: an empty body → empty summary, a duplicate add leaves the name unchanged, the 60 limit.
9. **`crash/collect.rs` + `crash/redact.rs` + `crash/text.rs`**: the redactor, `fold_repeats`/`tail_lines`/`head`, `mods_from_log`, `java_from`, `ram_mb` (exists as `launch::memory::ram_mb`; reuse it), `drops_from_log`/`drop_file`, `collect`, `pending_hs_err`, seen, update failure, `registrar_falha`/`launch_failure_report`/`detalhe_do_erro`.
   - Port all crash tests and the falha-ao-abrir test.
   - Rust has no `.cause` chain or `stack`: define `detalhe` from the error chain (`Error::source`) and accept that the text differs.
10. **`crash/net.rs` + `crash/gpu.rs` + `crash/windows_events.rs` + `crash/send.rs`**: `network_check` (reuse `status::ping` and the hickory SRV with the public-resolver fallback), `tcp_connect`, the GPU source (above), the PowerShell events, and `send` (POST, UA, 30 s, no retry, the server's message or the fixed pt-BR text).
11. **Tauri commands and `tauri.ts`** for every method in §8, the dialog plugin, the asset scope, the report cooldown/hashes moved out of `localStorage`, and `failed()` → `launcher.log` + `lastFailure` in `AppState` (for launch and verify, servers and instances).

**Parity checks**
- The instances golden (task 4).
- Install a Fabric and a Forge 1.20.1 instance with 5.4.2 and with Rust into two data dirs, then compare `common/` hash by hash (libraries, `.processado` present, processor outputs).
- Import the same `.mrpack` in both and diff `instancias/<id>/jogo`.
- Export from both and compare `modrinth.index.json`, ignoring zip order.
- Crash `collect` on the same fixture dirs → identical `files[]` text.
