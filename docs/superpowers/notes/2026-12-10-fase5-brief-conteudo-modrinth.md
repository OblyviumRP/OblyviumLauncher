# Fase 5 — levantamento: conteúdo do perfil, Modrinth e CurseForge (5.4.2)

# Brief: profile content, Modrinth, CurseForge, rich text and `.oblyvium` additions (Electron → Rust)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. Source of truth is `origin/main` (5.4.2). Files read:
- `app/assets/js/contentmanager.js` (369 lines), `modrinth.js` (618), `curseforge.js` (388), `richtext.js` (67), `adicoes.js` (192), plus `core/baixador.js` (used by `adicoes`) and `core/launchservice.js:263-283,359-366` (blocklist at launch).
- `ui/src/backend/electron.ts` (1577) and `ui/src/backend/types.ts` (355).
- `index.js:201-213`: the only IPC handler involved is `TRASH_ITEM`. Everything else runs in the renderer, with Node and `electron.shell`.
- Tests: `test/contentmanager.test.js` (178), `test/modrinth.test.js` (352), `test/curseforge.test.js` (107), `test/helpers/fakeModrinth.js` (188), `test/helpers/fakeCurseForge.js` (116). **No tests exist for `adicoes.js` or `richtext.js`.**

Last 5.x commits on these files: `07dd68e` (.oblyvium, #88), `95175b3` (player modpacks, #87), `995ff46` (CurseForge, #75). Per spec §8 "Congelamento", re-read `git log origin/main -- <file>` when the plan starts.

**Corrections to what the spec assumes:**
- **Module name clash.** Spec §4 maps `contentmanager` → `content`, but `crates/launcher-core/src/content/` is already the **signed content** module from Fase 3 (`content/mod.rs:1-14`; the spec called it `conteudo`). Profile content needs another name. I suggest `profile_content` (code is in English).
- **The staff blocklist is not ported yet, and nothing tells the player.** `prepare.rs:119-129` ports `disableModsOnVersionChange` and the signed content, but **not** `disableBlockedContent` (`launchservice.js:263-283`). `PlayEvent` in `ui/src/backend/tauri.ts` has no `blocked` kind, so `onBlocked` is never called. Today a player on 6.0 can launch with a blocked mod. The UI promises the opposite: "Mods que a staff bloqueia são desativados ao jogar" (`ui/src/store/launcher.ts:270`).
- **`updateContent(…, versionId)` ignores `versionId`.** 5.x uses an in-memory map filled by the last `listContent` (`electron.ts:754,787-788`). If that map has no entry (after a restart, or before the list was loaded), the call returns quietly and nothing is updated.
- **`describeAdditions` is sync** (`types.ts:287`). The only caller is `ui/src/store/launcher.ts:255`, inside a `try`. Changing the contract to `Promise<AdditionsInfo>` and adding one `await` there also works with `electron.ts`, because `await` on a plain value is fine. That is simpler than reading the file in `pickAdditions`, which would not cover drag and drop (`app-shell.tsx:83`).
- **Rich text no longer needs Node isolation, but it still needs sanitizing.** `richtext.js:3-4` sanitizes because the 5.x renderer has Node. In Tauri, `tauri.conf.json` has `"csp": null`, so an XSS in a project body could call any allowed `invoke`. Sanitizing is still required. It can run in Rust (spec) or in the UI, and `ui` already depends on `marked` and `dompurify` (`ui/package.json:33,40`). See §7.
- **Drag and drop cannot work as written.** `pathForFile` uses `webUtils.getPathForFile` (`electron.ts:725-727`). In Tauri the main window (`src-tauri/src/main.rs:54`) keeps the default `dragDropEnabled`, so on Windows HTML5 `drop` gets no files and `app-shell.tsx:74-95` never fires. Spec §4.4 plans to use the window drag-drop event, which needs `onDragDropEvent` in `tauri.ts` and a decision on the HTML overlay (`over` state).
- **No dialog plugin.** `uploadContent`, `pickAdditions` and `exportAdditions` use native open/save dialogs. Neither `tauri-plugin-dialog` nor `rfd` is in `Cargo.lock`, so a new dependency is needed.
- **Screenshots return `file://` URLs** (`electron.ts:815`). The Tauri webview cannot load them. Spec §4.3 says to use the asset protocol, but `tauri.conf.json` has no `assetProtocol` scope yet.

## 1. Paths and folders

- `gameDir(serverId, profileId)` (`electron.ts:265-268`):
  - for a player instance (`inst-[0-9a-f]{8}`, `instancias.js:5,30`): `<data>/instancias/<id>/jogo`;
  - otherwise `ProfileManager.getGameDir`, already ported as `instance::game_dir` (`instance.rs:18`).
  - **Every content method works for instances too.**
- Folders per type (`modrinth.js:40-44`, `contentmanager.js:34-36`): `mod` → `mods`, `resourcepack` → `resourcepacks`, `shader` → `shaderpacks`.
- Files `contentmanager` reads and writes:
  - `options.txt` (resource packs);
  - `optionsshaders.txt`, `config/oculus.properties` and `config/iris.properties` (shaders, `contentmanager.js:24-30`);
  - `.versao-minecraft` (`servermigration.js:14`, already in `instance.rs:13`).
- Download temp files: `<dest>.part` (`modrinth.js:409`, `baixador.js:56`).

## 2. Constants, endpoints and HTTP

**Modrinth** (`modrinth.js:24-37`)
- `API = process.env.OBLYVIUM_MODRINTH_API || 'https://api.modrinth.com/v2'`. The env override is for tests only.
- `USER_AGENT = 'OblyviumRP/OblyviumLauncher/<package.json version>'`. Rust already builds the same string (`download/mod.rs:72`, `feeds/mod.rs:13`).
- got 11 instance: `responseType:'json'`, `timeout: 15000` (whole request), `retry: 1`.
  - That means one extra try, **GET only** (got does not retry POST), on network errors and 408/413/429/500/502/503/504/521/522/524. `Retry-After` is honoured.
- Errors: HTTP 429 → `ModrinthError('RATE_LIMITED')` (`58-63`). Any other error is rethrown raw (got `HTTPError`, `RequestError`…).
- No API key. `PAGE_SIZE = 20`. `SORTS = ['relevance','downloads','newest','updated']` is exported, but `search` does not validate `sort`.

| Call | Method / path | Body / query | Where |
|---|---|---|---|
| identify | `POST version_files` | `{hashes:[sha1…], algorithm:'sha1'}` → map hash→version | `179` |
| updates | `POST version_files/update` | `{hashes, algorithm:'sha1', loaders:[…], game_versions:[mc]}`, **one call per type** | `569-574` |
| categories | `GET tag/category` | filter `project_type===type && header==='categories'`, names sorted | `276-282` |
| search | `GET search` | `query, facets=JSON, index, limit=20, offset` | `310-312`, `327-329` |
| project | `GET project/<encodeURIComponent(idOrSlug)>` | | `333-335` |
| projects | `GET projects?ids=<JSON array>` | | `344` |
| versions | `GET project/<id>/version` | `loaders=JSON, game_versions=JSON` | `358-363` |
| file | `got.stream(file.url)` | only `user-agent`; timeouts `lookup 10 s, connect 15 s, secureConnect 15 s, response 30 s, send 30 s, socket 60 s`; no total cap | `420-426` |

- Download retries: nothing is configured on the stream. I did not check whether got 11 retries a stream by default; treat it as "no retry". Redirects are followed.

**CurseForge goes only through the site** (`curseforge.js:10-29`)
- `API = process.env.OBLYVIUM_CURSEFORGE_API || 'https://api.oblyvium.com.br/api/launcher/curseforge'`. Same UA, same got options (15 s, retry 1).
- **The launcher holds no CurseForge key.** The site adds `x-api-key` from its `CURSEFORGE_API_KEY` env var. In the worktree `E:\Oblyvium-Projects\oblyvium-website-regras` this is `src/lib/launcher/curseforge.ts`, `encaminharCurseForge`, and the route is `src/app/api/launcher/curseforge/[...caminho]/route.ts`. Never put a key in the launcher.
- What the site allows (useful for test fixtures and to avoid 404s):
  - GET `v1/mods/search` (params `searchFilter, classId, categoryId, categoryIds, gameVersion, modLoaderType, sortField, sortOrder, index, pageSize, slug`; **`gameId=432` is added by the site**);
  - GET `v1/mods/<id>`, `v1/mods/<id>/description`, `v1/mods/<id>/files` (`gameVersion, modLoaderType, index, pageSize`), `v1/mods/<id>/files/<id>`;
  - GET `v1/categories` (`classId, classesOnly`, plus `gameId`);
  - POST `v1/mods` `{modIds ≤500}` and POST `v1/fingerprints/432` `{fingerprints ≤1000}`, with a strict schema and the body capped at 64 KiB.
  - The site rate-limits to 300 requests/min per IP, has a 5-minute GET cache and a 15 s upstream timeout. It maps upstream 401/403/5xx to 502 and upstream 429 to 429.
  - Any param outside the whitelist is dropped quietly, and each value is cut to 200 chars.
- Constants (`15-21`):
  - `CLASSES {mod:6, resourcepack:12, shader:6552}`, `LOADERS {forge:1, fabric:4, quilt:5, neoforge:6}`, `LOADER_NAMES {forge:'Forge', …}`;
  - `SORTS {relevance:2, downloads:6, updated:3, newest:11}`, `REQUIRED_DEPENDENCY = 3`, `RELEASE = 1`;
  - `DOWNLOAD_HOST = /(^|\.)forgecdn\.net$/`, `MAX_RESULTS = 10000`, `PREFIX = 'cf:'`.
- Every response is unwrapped as `.data` (`49-63`). Errors (`39-47`):
  - an existing `ModrinthError`/`CurseForgeError` passes through;
  - 429 → `RATE_LIMITED`;
  - anything else → `CurseForgeError('UNAVAILABLE', err.message)`;
  - all of them carry `source = 'curseforge'`.
- CurseForge downloads use `Modrinth.downloadChecked` (UA header, `.part`, the same timeouts). The test env `OBLYVIUM_CURSEFORGE_DOWNLOAD_ORIGIN` lets the fake origin bypass the host check (`303-304`).

**`.oblyvium` imports** use `Baixador.downloadAll` (`baixador.js:91-144`):
- UA `'OblyviumRP/OblyviumLauncher'` **with no version** (`61`);
- timeouts `lookup 10/connect 15/secureConnect 15/response 30/socket 60 s`, `retry: 0` on the stream, but **3 attempts per file** (`128-140`);
- 24-way verify pool, 12-way download pool, abort through the signal.

## 3. `contentmanager.js`: local operations

**List** (`listFiles`, `139-164`)
- Entries are `readdir` sorted with `localeCompare`. `instance.rs:50` already approximates this with lowercase sort.
- Mods: the name without `.disabled` must match `/\.jar$/i`. `enabled = !endsWith('.disabled')`.
- Resource packs and shaders: `/\.zip$/i`, files only. **Folder packs and `x.zip.disabled` are not listed.**
- A missing folder gives `[]`. A `stat` failure throws.
- Resource pack `enabled` = present in `options.txt` `resourcePacks` as `file/<name>`. Shader `enabled` = equal to the active shader.

**`options.txt` / properties IO** (`38-66`)
- Read: split on `/\r?\n/` and drop the last empty element.
- Write: `lines.join('\n') + '\n'` after `ensureDir`. **⚠ This normalises CRLF to LF and adds a trailing newline.**
- `getProp`/`setProp` use the first line that starts with `key=`; setProp appends if there is none.

**Resource packs** (`68-104`)
- The line starts with `resourcePacks:`. Its JSON is parsed. If the line is missing, the JSON is invalid or it is not an array → `['vanilla']`. Non-strings are filtered out.
- Writing keeps the built-ins (entries without `file/`) in place and appends `file/<name>` in order. The format is `resourcePacks:` + `JSON.stringify` (no spaces).
- If the line is missing, it is appended at the end.
- Enabling appends at the end of the load order, and disabling removes the entry (`187-191`).

**Shaders** (`26-30`, `109-134`)
- Three configs, in this order:
  - `optionsshaders.txt` (no enabled key, "off" value `OFF`);
  - `config/oculus.properties` (`enableShaders`, off `''`);
  - `config/iris.properties` (same as oculus).
- Active = the first config whose `shaderPack` is non-empty, not its off value, not `(internal)`, and whose enabled key is not `'false'`.
- `setActiveShader(name|null)` **writes all three files and creates them if missing** (the test asserts `iris.properties` exists). It sets `shaderPack=<name or off>` plus `enableShaders=true|false`.
- **⚠ Turning any shader off turns shaders off entirely** (`setEnabled(shader, x, false)` → `setActiveShader(null)`, `192`), even when `x` was not the active one. `removeContent` (non-mod) calls it first (`electron.ts:777`), so removing an inactive shader also turns off the active one. Port as is, or fix it as a deliberate change.

**Mods enable/disable** (`169-186`)
- The file is renamed to or from `.disabled`. A no-op returns the same name.
- If the destination exists → `Error('Destination exists: <next>')` with `code = 'DESTINATION_EXISTS'`, and nothing changes.

**`remove`** (`196-204`): resource pack → disable first; shader → turn off only if it is the active one; then `fs.remove`.

**Describe / identify / blocklist** (`211-369`)
- `describe(gameDir, type)`:
  1. Modrinth `identifyFiles` (sha1 of the **actual file, `.disabled` included**) + `getProjects`.
  2. Files left over → CurseForge `identifyFiles`.
  3. Each source is in its own `try`; a failure is logged and the file is left without `project`/`version`.
  - Shapes:
    - Modrinth: `project {id, slug, title, iconUrl: icon_url}`, `version {id, number: version_number}`;
    - CurseForge: `project {id:'cf:<id>', slug, title: mod.name, iconUrl: logo?.thumbnailUrl ?? null}`, `version {id: String(file.id), number: file.displayName}`.
- `installedProjects(gameDir)` (`310-325`): every type, enabled or not.
  - It returns the Modrinth project ids, `slug:<lowercase slug>` for each, and `cf:<id>` for files Modrinth did not know.
  - **⚠ The Modrinth `identifyFiles` call is outside the `try`**, so a Modrinth outage throws. CurseForge failures are swallowed.
- `findBlocked(gameDir, blocklist)` (`333-369`): enabled files only, Modrinth first, then CurseForge for the rest.
  - Returns `{fileName, type, title}`. The test asserts that duplicates with the same hash are all reported.
  - **⚠ A Modrinth failure throws.** The caller `disableBlockedContent` catches it, warns and **skips the whole check** (fail-open, `launchservice.js:265-270`). CurseForge failures are swallowed.
- `updateFile` (`261-272`): remembers whether the file was an enabled pack or the active shader, calls `Modrinth.update`, then points the pack or shader at the new name.

**Blocklist at launch** (`launchservice.js:263-283`, called at `366` after `disableModsOnVersionChange`, before the signed content)
- For each blocked item, `setEnabled(…, false)`, then `h.onBlocked([{fileName, type, title}])`. Errors are logged per item.
- Instances use an **empty** blocklist (`electron.ts:378`).

## 4. `modrinth.js` behaviours

- `getServerTarget(serv)` (`87-98`): first **top-level** module of type `ForgeHosted`/`Forge` → `forge`, `Fabric` → `fabric`, otherwise `loader: null`. `gameVersion = rawServer.minecraftVersion`. For instances: `{gameVersion: mcVersion, loader: loader==='vanilla' ? null : loader}` (`electron.ts:160-162`).
- **Blocklist** (`getBlocklist`, `104-111`): **one shared set**.
  - `rawServer.modrinth.blocked[]` → `String(b).toLowerCase()`.
  - `rawServer.curseforge.blocked[]` → `cf:<n>` if all digits, otherwise lowercased.
  - Modrinth `isBlocked` (`117-120`) tests `(project_id ?? id).toLowerCase()` and `slug.toLowerCase()`. So **a slug listed under `modrinth` also blocks a CurseForge mod with that slug, and the reverse.**
  - In Rust: `Server.raw["modrinth"]["blocked"]` (`distro/mod.rs:61-66` keeps `raw`).
- `loadersFor` (`123-129`): mod → `[loader]`, shader → `['iris','optifine']`, everything else → `['minecraft']`.
- **Caches** (all in memory, per process):
  - sha1 per `path|size|mtimeMs`, never expires (`131-140`);
  - version by hash and project by id, TTL 10 min, misses cached as `null` (`142-144,176-183,337-349`);
  - categories: one promise for the session, reset on failure (`268-283`);
  - modpack projects per `serverId@distroVersion` (`214-266`).
- `identifyFiles` maps every path, duplicates included.
- **Search** (`295-319`):
  - Vanilla + `mod` → empty, no request.
  - Facets: `[[project_type:T],[versions:MC]]`, then (not for resourcepack) `[categories:<loader>…]`, then (mod only) `['client_side:required','client_side:optional']`, then one `[categories:c]` per category.
  - `index = (sort==='relevance' && !query) ? 'downloads' : sort`.
  - Blocked hits and hits whose `project_id` is in `packProjects` are filtered out **after** paging. `total` is Modrinth's `total_hits`, so pages can come back short.
- `searchModpacks` (`321-331`): facets `[[project_type:modpack],['categories:fabric','categories:forge']]` plus categories. No filtering.
- `getCompatibleVersion` (`354-365`): vanilla mod → `null`. Otherwise it takes the first `version_type==='release'`, else `versions[0]`, else `null`.
- **`safeFileName(name, type)`** (`371-401`): rejects (`BAD_FILENAME`):
  - a non-string, `''`, `.` or `..`;
  - `basename(name) !== name`, chars `[<>:"/\\|?*\x00-\x1f]`, or reserved device names `/^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i`;
  - an extension other than `.jar` (mod) / `.zip` (resourcepack, shader), compared lowercase.
  - It differs slightly from Rust `download::windows_safe` (`download/mod.rs:61-67`), which also rejects a trailing `.` or space and accepts `com0`. Keep a dedicated port so the test vectors match exactly.
- **`downloadChecked(url, dest, algo, expected, label)`** (`408-439`): streams to `<dest>.part` while hashing.
  - On any error it removes `.part` and rethrows. On a hash mismatch (compared against `expected.toLowerCase()`) it removes `.part` and throws `HASH_MISMATCH 'Hash mismatch for <label>'`. Then it moves with overwrite.
  - Modrinth files use **sha512**. Pack mods use md5. CurseForge uses sha1, else md5.
- **`resolveInstall`** (`459-500`): a depth-first walk, de-duplicated by project id. For each project, in order:
  1. blocked → `BLOCKED {title, dependency}`;
  2. in `packProjects` or `installedProjects` **by id only** → a dependency is skipped, the root gets `ALREADY_INSTALLED`;
  3. `project_type` not in TYPES → `UNSUPPORTED_TYPE`;
  4. no compatible version → `NO_COMPATIBLE_VERSION`;
  5. recurse into `dependency_type==='required'` deps that have a `project_id`;
  6. push `{project, version, file: primary ?? files[0], type}`.
  - The plan lists dependencies first.
- **`install`** (`513-540`):
  1. Validate every name (`safeFileName`).
  2. Any destination exists → `DESTINATION_EXISTS`, before any download.
  3. Download in order. On failure, remove the files this install already wrote, then rethrow.
  - Returns the file names. **⚠ `x.jar.disabled` existing does not block installing `x.jar`.**
- **`checkUpdates`** (`551-584`): one POST per type (mods skipped on vanilla). A file has an update when the returned version's files contain no file with `hashes.sha1 === hash`. Duplicates are all mapped.
- **`update(filePath, newVersion, type?)`** (`599-618`):
  - keeps the `.disabled` suffix;
  - the type is inferred from the old extension only when not given;
  - dest ≠ old and exists → `DESTINATION_EXISTS`;
  - downloads to the dest, then removes the old file when the name changed. Returns the new name.
- **`getModpackProjects(serv, {download, extra})`** (`233-266`): the Modrinth ids, `slug:`s and `extra` ids (CurseForge `projectIds`) of the `ForgeMod`/`FabricMod` modules at any depth (`modpackFiles`, `195-212`).
  - With `download: true`, missing pack mods are **downloaded first** (md5-checked, into the pack paths in `common`).
  - The result is cached only when no file was missing, and the cache entry is dropped on failure.
  - `electron.ts:361-370` caches one promise per server. Search uses the lenient form (`strict=false`, errors → empty set); install uses `strict=true`. Rust can reuse `distro::files::local_path` (`files.rs:25`) and the md5 `Algo`.

## 5. `curseforge.js` behaviours

- Ids: `isId` = starts with `cf:`. `modIdOf` requires `/^cf:(\d{1,10})$/`, otherwise `NOT_FOUND 'Invalid CurseForge id: …'` before any request (test `cf:../x`).
- **`fingerprint(buf)`** (`97-132`): MurmurHash2, seed 1, over the bytes **with 9/10/13/32 removed**. The length is the stripped length. `h = 1 ^ len`, `m = 0x5bd1e995`, little-endian 4-byte blocks, tail `h ^= k; h *= m`, then `h ^= h>>>13; h *= m; h ^= h>>>15`. Returns u32. In Rust, use `u32::wrapping_mul` and a whole-file read. **Test vector: empty → `1540447798`.** The cache key is `path|size|mtimeMs`.
- `identifyFiles` (`160-202`):
  - fingerprints not fresh (TTL 10 min) → POST `v1/fingerprints/432 {fingerprints}` in chunks of 1000;
  - collect `exactMatches`, then `getMods` = POST `v1/mods {modIds}` in chunks of 500;
  - cache each match under `match.file.fileFingerprint` as `{mod, file}`, and misses as `null`.
- `categories(type)` (`209-226`): GET `v1/categories?classId=N`, keep `parentCategoryId === classId` (top level), names sorted with `localeCompare`. Cached per type, dropped on failure. An unknown type gives `[]`.
- **Search** (`228-266`):
  - Empty result when the type is unknown, for a vanilla mod, or when `offset+20 > 10000`.
  - Query: `classId, gameVersion, sortField = SORTS[sort] ?? 2, sortOrder='desc', index=offset, pageSize=20`, `searchFilter` if there is a query, `modLoaderType` for mods.
  - Categories are mapped by name to ids; unknown names are dropped and at most 10 kept, sent as `categoryIds=JSON`.
  - Hits that are blocked or `isKnown(packProjects)` (`cf:<id>` **or `slug:<slug>`**) are filtered out. `total = min(pagination.totalCount, 10000)`.
- `getCompatibleFile` (`276-294`): GET `v1/mods/<id>/files?gameVersion&pageSize=50[&modLoaderType]`.
  - Keep `isAvailable` files whose `gameVersions` include the MC version and, for mods, `LOADER_NAMES[loader]`.
  - Sort release first, then newest `fileDate`. Vanilla mod → `null`.
- `checkedUrl` (`296-308`): `downloadUrl` that is not a URL (null when the author forbids third-party downloads) → `NO_DOWNLOAD {title, url: links.websiteUrl}`. Not https or not `*.forgecdn.net` → `NO_DOWNLOAD` (message `Unexpected download host…`).
- `expectedHash` (`310-320`): `algo 1` sha1, else `algo 2` md5, else `HASH_MISMATCH 'No hash announced…'` (thrown while building steps, before any download).
- `resolveInstall` (`322-361`): de-duplicated by modId **before** the fetch.
  - blocked → `BLOCKED`; known by `cf:id` or `slug:` → skip/`ALREADY_INSTALLED`; `typeOf(classId)` null → `UNSUPPORTED_TYPE`; no file → `NO_COMPATIBLE_VERSION`.
  - `checkedUrl` runs **before** recursing into `relationType === 3` deps.
- `install` (`363-388`) mirrors Modrinth: `safeFileName`, then `expectedHash`, then the destinations-exist check, then download and cleanup on failure.
- Asymmetry: CurseForge checks `slug:` against what is installed or in the pack (cross-source). Modrinth checks ids only.

## 6. Contract methods and their 5.x behaviour (`electron.ts`)

Error mapping:
- `asUserError` (`323-330`): an error with `code` or a `ModrinthError` goes through `modrinthMessage` (`275-307`).
- `instanceError` (`194-198`) is used for additions and maps `MRPACK_MESSAGES` (`182-192`).
- All text goes through `t()`.

**Player-facing messages (keep verbatim):**
- `BLOCKED`: `'Não dá para instalar: ele precisa de {title}, que é proibido pela staff.'` (dependency) / `'{title} é proibido pela staff.'`
- `ALREADY_INSTALLED`: `'{title} já está instalado neste perfil.'`
- `NO_COMPATIBLE_VERSION`: `'{title} não tem versão para este servidor.'`
- `HASH_MISMATCH`: `'O arquivo baixado veio diferente do esperado e foi descartado. Tente novamente.'`
- `RATE_LIMITED`: `'Muitas buscas seguidas, aguarde alguns segundos.'`
- `DESTINATION_EXISTS`: `'Já existe um arquivo com esse nome na pasta.'`
- `BAD_FILENAME`: `'O arquivo anunciado pelo CurseForge tem um nome inválido e foi recusado.'` / `'O arquivo anunciado pela Modrinth tem um nome inválido e foi recusado.'`
- `NO_DOWNLOAD`: `'O autor de {title} só permite baixar pelo site do CurseForge.'`
- `UNSUPPORTED_TYPE`: `'Esse tipo de conteúdo não é suportado pelo launcher.'`
- `EBUSY/EPERM/EACCES`: `'O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.'`
- `ENOENT/ENOSPC`: `'Não foi possível ler a pasta do perfil.'`
- default: `'Não foi possível falar com o CurseForge. Verifique a conexão e tente de novo.'` / `'Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.'`
- **Any got error has a `code`, so a Modrinth 404 or timeout also shows the default message.** `NOT_FOUND`/`UNAVAILABLE` from CurseForge show the CurseForge default.
- Additions codes: `NOT_ADDITIONS` `'O arquivo não é um pacote de adições do Oblyvium.'`, `EMPTY` `'Nada para compartilhar com essas opções.'`, `MISSING` `'O pacote está incompleto. Peça para gerarem de novo.'`, `BAD_URL` `'O modpack pede arquivos de sites não permitidos e foi recusado.'`, `BAD_PATH` `'O modpack tem um caminho de arquivo inválido e foi recusado.'` (the last two are mrpack wording, reused for `.oblyvium`).

| Method | 5.x behaviour | Error title |
|---|---|---|
| `listContent(s,p,type)` (736-766) | `describe`, then `checkUpdates` (Modrinth-recognised files only, skipped for vanilla mods; errors swallowed). Fills `pendingUpdates[dir\|type\|file]`. `title` = project title or the file name without `.disabled` and `.jar/.zip`. `update {id, number}` | none (throws raw) |
| `setContentEnabled` (767-773) | `ContentManager.setEnabled` | `Não foi possível alterar o item` |
| `removeContent` (774-784) | Non-mod: disable first. Then `TRASH_ITEM` (`shell.trashItem`, `index.js:201-213`); if the trash fails → `fs.remove`. **`fileName` is not validated** | `Não foi possível remover o item` |
| `updateContent(…, versionId)` (785-795) | Uses the version from `pendingUpdates`, **ignores `versionId`**, no-op if missing. Modrinth only | `Não foi possível atualizar` |
| `openContentFolder` (796-799) | `ensureDir` + `shell.openPath` | none |
| `screenshots` (807-819) | `<gameDir>/screenshots`, `/\.(png\|jpe?g)$/i`, newest mtime first, max 60, `{name, url: file://…}`. Any error → `[]` | none |
| `latestLog` (820-828) | `logs/latest.log` as UTF-8, split `/\r?\n/`, last 400 lines joined with `\n`. Error → `null` | none |
| `openGameFolder(s,p,sub?)` (829-832) | `path.join(gameDir, sub)`, **`sub` not validated** (UI passes `screenshots`/`logs`) | none |
| `categories(type, source)` (834-841) | CurseForge or Modrinth. Any error → `[]` | none |
| `search(o)` (842-917) | `modpack` → always Modrinth `searchModpacks`, `installed` from the instance list. Otherwise `selectedTarget()` (selected instance or selected server + profile, `375-383`), pack projects (lenient) + `installedProjects` (errors → empty). Hit mapping at 878-890 (CurseForge) and 899-911 (Modrinth) | `Busca indisponível` |
| `project(idOrSlug)` (918-1009) | CurseForge: project + description HTML + compatible file, gallery `https:` only, `license: null`, `pageUrl = links.websiteUrl \|\| https://www.curseforge.com/minecraft/mc-mods/<slug>`. Modrinth modpack branch uses `Mrpack.modpackVersion` (instances half). Content: `pageUrl https://modrinth.com/project/<slug>`, `follows = followers`. `bodyHtml = RichText.render` | `Projeto indisponível` |
| `install(projectId)` (1010-1022) | **Serialised** through `installQueue`. Strict pack projects (may download pack mods) + `installedProjects` (**not** caught, so Modrinth down fails even a CurseForge install), then CurseForge or Modrinth `install` | `Não foi possível instalar` |
| `exportAdditions(s,p,include)` (1024-1039) | Official server only (`server()` throws `Servidor não encontrado`). Save dialog title `Compartilhar adições`, default `<name without <>:"/\|?*>-adicoes.oblyvium`, filter `oblyvium`. Cancel → `null`. Returns `{file, counts}` | `Não foi possível exportar as adições` |
| `pickAdditions` (1040-1047) | Open dialog `Escolha um pacote de adições (.oblyvium)` | none |
| `describeAdditions(file)` (1048-1063) **sync** | `{serverId, serverName (distro name ?? index nome ?? id), available: target exists && rawServer.mobile == null, minecraft, mcMismatch, counts}` | `Pacote inválido` |
| `importAdditions(file,h)` (1064-1076) | Re-reads the index (**outside the try**). Busy/running → `UserError('Jogo aberto','Feche o jogo antes de importar as adições.')`. Imports into the **selected profile** of the server from the file. `onProgress(percent ?? 0)`. Returns the serverId | `Não foi possível importar as adições` |
| `uploadContent(s,p,type)` (1257-1269) | Multi-select dialog `Escolha os arquivos`, filter `jar` or `zip`. Copies with **overwrite** under the source basename. Returns the count | none |
| `showFile(path)` (1567-1569) | `shell.showItemInFolder` | none |
| `pathForFile(file)` (725-727) | `webUtils.getPathForFile` | none |

In Rust, `tauri-plugin-opener` (already a dependency) covers `open_path` and `reveal_item_in_dir`, and `instance::move_to_trash` (`instance.rs:85`) covers the trash.

## 7. `richtext.js`

- `render(md) = sanitize(marked.parse(md, {gfm:true}))`. CurseForge descriptions are HTML and go through `marked` too.
- Allowed tags: `a b blockquote br center code del details div em h1-h6 hr i img li ol p pre s span strong sub summary sup table tbody td th thead tr u ul`.
- Allowed attributes: `href src alt title width height align`.
- `href`/`src` are re-parsed with `new URL`: kept only if `https:` and written back normalised (`url.href`), otherwise removed.
- Every `img` gets `loading="lazy"` and every `a` gets `rel="noopener noreferrer"`.
- The test fixture body (`fakeModrinth.js:50`) has a `<script>`, an `onerror` and a `file:///` link, but **no test asserts on rendering**.
- Rust option: `pulldown-cmark` + `ammonia`. Neither is in `Cargo.lock`; `html5ever 0.40` is. Note that pulldown-cmark has no GFM bare-URL autolinks, so the output will differ slightly from `marked`.
- UI option: run `marked` + `DOMPurify` in `tauri.ts` (both already in `ui`). It is the same code, with zero drift.
- Either way, set a CSP (today `null`).

## 8. `adicoes.js` (`.oblyvium`)

- **Format:** a zip with `oblyvium-adicoes.json` (pretty JSON, 2 spaces), `{formato:1, servidor:{id, nome, minecraft}, criado: ISO, files:[…]}`, plus embedded files under `arquivos/<rel>`.
  - A `files` entry is either `{path}` (embedded) or `{path, url, sha1, size}` (link).
- **`collect` (`75-97`):**
  - mods: top-level `mods/*.jar` only (case-insensitive), **so `.jar.disabled` is never exported**;
  - resourcepacks: everything under it, recursively;
  - shaderpacks: everything except `*.txt`;
  - config: everything, recursively;
  - options: `options.txt`, `optionsof.txt`, `optionsshaders.txt` if present.
  - `walk` skips `*.part` and follows `stat` (symlinks). A missing dir gives `[]`.
- **Export (`107-142`):**
  - Nothing collected → `EMPTY`.
  - Top-level files in `mods/resourcepacks/shaderpacks` are identified on Modrinth (a failure means embed everything).
  - A file is linked only when a version file has the **same `filename` as the local basename** and the local file is not `.disabled`. Otherwise it is embedded. Returns the counts.
  - **Export of instances is not offered** (`server()` only).
- **`summarize`:** counts per category by top folder (`mods`, `resourcepacks`, `shaderpacks`→`shaders`, `config`→`configs`, anything else → `options`).
- **Read (`144-159`):** no index entry, or `formato !== 1`, or no `servidor.id`, or `files` not an array → `NOT_ADDITIONS`.
  - ⚠ Raw English errors still reach the player: a non-zip makes AdmZip throw and invalid JSON throws `SyntaxError`.
- **Import (`161-192`):**
  1. Every `path` goes through `safeJoin(gameDir, rel)` (`25-35`): `\`→`/`; reject empty, leading `/`, a drive letter, and `..`/`.`/empty segments; the resolved path must stay inside `gameDir`. Otherwise → `BAD_PATH 'Caminho inválido: …'`.
  2. Link entries: the host must be exactly `cdn.modrinth.com`, otherwise `BAD_URL`. Embedded entries: a missing zip entry → `MISSING`.
  3. Downloads run first through `Baixador.downloadAll`. A valid existing file is skipped. **⚠ Without `sha1` the file is not verified** (size only). The final file is replaced.
  4. Then **every embedded file is written over the existing one** (`fs.outputFile`).
  - ⚠ Paths are **not limited to the five categories**: any path inside `gameDir` is accepted (e.g. `oblyvium/em-uso.txt`, `saves/…`).
  - No blocklist check at import; the blocklist runs at the next launch.
  - Progress events come from `Baixador` (`{phase, percent}`). Embedded writes send none.
  - Rust can reuse `download::safe_join` (stricter: it also rejects device names and a trailing dot) and `download::engine::download_all` (sha1 `Algo`; note it does not skip already-valid files, so call `verify` first). The `zip` crate is already a dependency.

## 9. What each test asserts (the spec to port)

**`contentmanager.test.js`** (fakes for both APIs)
1. `listFiles` mod: `a.jar` on, `b.jar.disabled` off, `leia.txt` ignored.
2. Rename `a.jar` ↔ `a.jar.disabled`, and the folder ends with `['a.jar']`.
3. Enabling over an existing `a.jar` → `DESTINATION_EXISTS` with `'Destination exists'` in the message, and both files unchanged.
4. `options.txt` `version…/resourcePacks:["vanilla","fabric"]/fov…` → enable x, enable y, disable x → exact text `…resourcePacks:["vanilla","fabric","file/y.zip"]…` with the other lines kept. `listFiles` gives x off, y on.
5. No `options.txt` → `resourcePacks:["vanilla","file/x.zip"]\n`.
6. `resourcePacks:null` / `{}` → `[]`. Enabling writes `["vanilla","file/x.zip"]`.
7. Shader s1 then s2 → active is s2. `optionsshaders.txt` = `shaderPack=s2.zip\n`. Oculus keeps its first line and appends `shaderPack=s2.zip\nenableShaders=true\n`. Iris is created. Disabling → `null`.
8. `remove` pack and active shader → both off and the pack folder empty.
9. `describe`: Modrinth file gets title `Iris` and version `1.0`; the unknown file has no `project`.
10. `updateFile` keeps the pack enabled under the new name.
11. `updateFile` with an existing destination → `DESTINATION_EXISTS`, the enabled list unchanged and the existing file untouched.
12. `installedProjects` = `[AAAAAAAA, CCCCCCCC, DDDDDDDD, slug:mapa, slug:pacote, slug:sodium]` (a disabled mod counts). `findBlocked` reports the enabled sodium and pacote only, with titles.
13. Two identical blocked files → both reported.
14. A version change disables only enabled mods, once (already ported in `instance.rs`).
15. A first run writes `.versao-minecraft` and leaves mods alone (already ported).

**`modrinth.test.js`** (TARGET `1.20.1`/forge)
- Search: exact facets list and `index=downloads` for an empty query; sodium (blocked) and mapa (in pack) removed. Shader facets `[iris,optifine]` with `index=newest`. Resourcepack has no loader facet.
- `getCategories`: mod `[optimization, utility]`, resourcepack `[decoration]`.
- `install('iris')` → `['sodium-1.0.jar','iris-2.0.jar']` with the right content. Pack and shader go to their folders.
- A blocked dependency → `BLOCKED {dependency:true, title:'Sodium'}` and no `mods/` folder.
- `ALREADY_INSTALLED` for the root. A dependency in the pack is skipped.
- `corrompido` (wrong sha512) → `HASH_MISMATCH` and `mods/` empty.
- `resolveInstall` order is `[[sodium,1.0,mod],[iris,2.0,mod]]`.
- identify → `BBBBBBBB`. `checkUpdates` → `2.0`. `update` keeps `.disabled` (`iris-2.0.jar.disabled`) and removes the old file.
- A 429 (with `retry-after: 0`) → `RATE_LIMITED`.
- `getServerTarget`/`getBlocklist` (lowercasing) and `isBlocked` by slug.
- `safeFileName` good and bad vectors, including device names and the `controller.jar`/`nullable.jar` false-positive guard.
- `hostil` (`../evil.jar`) and `invalido` (`..` after a good dependency) → `BAD_FILENAME` and no `mods/` folder.
- `quebrado` (404 after the dependency) → the dependency is removed.
- An existing destination → `DESTINATION_EXISTS` with **zero `/files/` requests**.
- `update`: bad names, a 404, a cut stream, an explicit type beating the extension guess, and an existing destination. All leave the original intact and no `.part`.
- Duplicates are identified and updated together.
- `getModpackProjects`: a partial scan is not cached. `download:true` fetches the missing pack mod (md5). A bad md5 → `HASH_MISMATCH` and no file.
- Vanilla: no mod search request, no compatible version, no mod updates.
- `extra` (type `plugin`) → `UNSUPPORTED_TYPE`.

**`curseforge.test.js`** (TARGET `26.3`/fabric)
- Fingerprint ignores whitespace; `abc` ≠ `abd`; empty = 1540447798.
- Search query params (`classId 6, gameVersion, modLoaderType 4, sortField 6, searchFilter`). Hits are `[cf-mapa, cf-lib, cf-velho]`, with `cf:102` and `slug:sodium` filtered out.
- Categories are top-level only. `categoryIds=[6814]`, with the unknown name dropped.
- A vanilla mod search makes no request.
- `install cf:100` → `['lib-cf-1.0.jar','mapa-cf-1.0.jar']`, no `resourcepacks/` (the optional dep 104 is ignored). The release file wins over the newer beta (`lib-cf-0.9` is `releaseType 2`).
- A dependency known by `slug:cf-lib` is skipped.
- A blocked dependency (by slug) → `BLOCKED`, `dependency:true`, `source:'curseforge'`, and no `mods/` folder.
- `cf:102` with no `downloadUrl` → `NO_DOWNLOAD` with the website url.
- `cf:105` (wrong version) → `NO_COMPATIBLE_VERSION`.
- The pack `cf:104` goes to `resourcepacks/`.
- `cf:../x` → `NOT_FOUND`.
- `identifyFiles` by fingerprint, and `projectIds` → `['cf:101']`.

**Fakes**
- Modrinth: routes `/v2/...` and `/files/<name>`, a dynamic search by facet type, `version_files` matched by sha1, `/update` returning `list[0]`, `limite` → 429.
- CurseForge: routes `/api/v1/...` and `/files/<name>`, files with `noDownload`.
- The Rust `testserver.rs` serves **static routes keyed by path and drops the query string and method** (`testserver.rs:62-63`). Asserting facets and CurseForge params needs it to record the query and method, or a small dynamic handler.

## 10. Rust already available

- `instance::game_dir`, `disable_mods_on_version_change`, `move_to_trash` (`instance.rs`).
- `download::{safe_join, write_atomic, client}` (`download/mod.rs`); `engine::download_all` with `.part`, Range resume and cancel (`engine.rs:299`).
  - `hash::Algo` has Sha1/Md5/Sha256 only, so **add `Sha512`** (`sha2` already provides it) for Modrinth.
- `distro::Server.raw` (blocklist, `mobile`), `Module.kind` (target loader), `distro::files::local_path` (pack mod paths).
- `prepare::run` (`prepare.rs:44-130`): the blocklist step goes between `disable_mods_on_version_change` (119) and the content sync (123). It needs a new `PlayEvent::Blocked { items }` in `play.rs` + `tauri.ts`.
- Already in the lock: `reqwest`, `serde_json`, `zip 9` (deflate), `sha1`, `sha2`, `md-5`, `url`, `trash`, `walkdir`, `urlencoding`, `percent-encoding`.
- `tauri-plugin-opener` is in the shell.
- **Missing:** a dialog plugin, an asset-protocol scope, `ammonia`/`pulldown-cmark` (if rich text stays in Rust).

## Suggested split into plan tasks

1. **`profile_content` local ops (no network).** Port `listFiles`, `setEnabled`, `remove`, `options.txt`/properties IO, resource pack and shader logic, and `folder(type)`. Port contentmanager tests 1-8.
   - Extra cases: CRLF `options.txt` becomes LF, `(internal)` shader, `enableShaders=false`, folder pack not listed, and the "disable an inactive shader" behaviour decided explicitly.
2. **`modrinth` client.**
   - HTTP wrapper (UA, 15 s, one GET retry, 429 → `RateLimited`), caches with TTL, `identify_files`, `get_projects`, `categories`, `search` (facets), `compatible_version`, `server_target`, `blocklist`/`is_blocked`, `safe_file_name`, and `download_checked` (sha512/sha1/md5, `.part`, cleanup).
   - Extend `testserver` for query and method. Port the Modrinth tests.
3. **`curseforge` client.** `fingerprint` (with vectors), `identify_files` (chunks of 1000/500), categories, search, `compatible_file`, `checked_url`, `expected_hash`. Base URL is the site, injectable for tests, and there is no key. Port the CurseForge tests.
4. **Install and update.** `resolve_install` + `install` for both sources (validate everything, check destinations, download, roll back), `check_updates`, `update`/`update_file`, `installed_projects`, `modpack_projects` (with `download`, reusing `distro::files` + md5), and the serialised install queue in the shell.
5. **Blocklist at launch.** `find_blocked` + disable inside `prepare::run`, plus `PlayEvent::Blocked` → `onBlocked`. Port contentmanager tests 12-13.
   - Decide whether to keep 5.x fail-open (Modrinth down means no check) or close it.
6. **Rich text.** Decide Rust (`pulldown-cmark` + `ammonia`) or UI (`marked` + `DOMPurify`). Add golden cases from the fixture body (script, `onerror`, `file:`, `javascript:`, uppercase `HTTPS:`). Set a CSP.
7. **`additions`** (`.oblyvium`). collect/summarize/export/describe/import with `safe_join`, the host allowlist, `engine::download_all`, and the `UserError` mapping. **Write the missing tests**: round-trip, `BAD_PATH` vectors, `BAD_URL`, `MISSING`, `NOT_ADDITIONS`, `.disabled` always embedded. Contract: make `describeAdditions` async and add an `await` at `launcher.ts:255`.
8. **Shell/contract wiring.** Tauri commands for every method in §6, the `ContentFile`/`SearchHit`/`ProjectDetails` DTOs tested against `mock.ts` examples, the dialog plugin (upload/pick/export), opener (`openContentFolder`, `openGameFolder` with `sub` restricted to a safe relative path, `showFile`), the asset protocol for `screenshots`, `latestLog`, and drag-drop paths through `onDragDropEvent` for `pathForFile`.

**Parity checks**
- Run the Node tests' fake servers (or copies of them) against the Rust clients to compare request URLs and bodies byte for byte.
- On one real profile folder (copied), compare `listContent` JSON from 5.x and Rust.
- After the same enable/disable sequence, compare `options.txt` and the three shader files.
- Compare `fingerprint` of every jar in a real `mods/` folder with Node's output.
