# Fase 2 — levantamento: distribuição, perfis e Java (5.4.2)

# Brief: distribution, profiles and Java config modules (Electron → Rust)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. `node_modules/helios-core/dist` exists, so the helios-core parts below come from the real source.

**Correction:** distrosync is at `app/assets/js/core/distrosync.js`, not `app/assets/js/distrosync.js`.

## Paths (configmanager.js)

- **Launcher dir:** Electron `app.getPath('userData')`. productName is "Oblyvium Launcher", so this is `%APPDATA%\Oblyvium Launcher`.
  - `config.json` lives here (line 45).
  - helios writes `distribution.json` here. In dev mode it reads `distribution_dev.json` instead.
- **Data dir:** `config.settings.launcher.dataDirectory`. Default is `<sysRoot>/.OblyviumLauncher`, where sysRoot is `APPDATA`, or `~/Library/Application Support` on macOS, or `HOME` (line 11-13).
  - `getCommonDirectory()` = `<data>/common` (285).
  - `getInstanceDirectory()` = `<data>/instances` (295).
  - Runtime = `<data>/runtime` (used by isManagedJava).
- **Legacy config:** `configPathLEGACY = <data>/config.json`. If it exists, `load()` moves it into the launcher dir (144).

## 1. distromanager.js (37 lines)

- `REMOTE_DISTRO_URL = 'https://launcher.oblyvium.com.br/distribution.json'`.
- It builds `new DistributionAPI(launcherDir, null, null, URL, devMode = URL==='')`. preloader.js:22-23 then sets `commonDir` and `instanceDir` on it.
- `pullRemote` is overridden (21-29): `got.get(url,{responseType:'json', timeout:10000, retry:0})`. On error it logs a warning and returns `{data:null}`.
- `getDistribution`, `getDistributionLocalLoadOnly` and `refreshDistributionOrFallback` are wrapped so the result goes through `JavaDefaults.apply(...)` (33-36).

helios `DistributionAPI.js` behaviour:
- `getDistribution()` loads once and caches `rawDistribution`.
- `_loadDistributionNullable`:
  - If not dev mode: try remote. On success it calls `writeDistributionToDisk` (`fs.writeJson(launcherDir/distribution.json)`). **⚠ This writes to the launcher dir.**
  - If remote fails: `pullLocal()` reads the file. A missing file or bad JSON gives `null`.
- `loadDistribution` throws `'FATAL: Unable to load distribution from remote server or local disk.'` when it gets null.
- `refreshDistributionOrFallback`: if the reload is null, it returns the current `this.distribution`, which can itself be null/undefined.
- `getDistributionLocalLoadOnly`: reads only the local file and throws if it is missing.

## 2. helios HeliosDistribution / HeliosServer / HeliosModule (`common/distribution/DistributionFactory.js`)

**HeliosDistribution**
- `resolveMainServerIndex` (19-40): the first server with `mainServer:true` wins. Every later server gets `mainServer=false`, which mutates the raw data. If no server has it, index 0 gets `mainServer=true`. With 0 servers it logs a warning and uses index 0.
- `getMainServer()`: the server at that index, or null.
- `getServerById(id)`: finds by `rawServer.id`, else null.

**HeliosServer**
- Fields: `rawServer`, `modules`, `hostname`, `port`, `effectiveJavaOptions`.
- `parseAddress`: `rawServer.address` is required. A `host:port` with a non-integer port throws. Without a port, the default is 25565.
- `parseEffectiveJavaOptions` (77-104):
  - Look at `javaOptions.platformOptions[]` with `platform === process.platform`. An exact `architecture === process.arch` match goes in slot 0; a platform-only match goes in slot 1.
  - Slot 3 holds the top-level `{distribution, supported, suggestedMajor}`.
  - Merge from the last slot to the first, whole-object overwrite: the most specific non-null slot replaces **all three** fields, including undefined ones.
  - Missing fields then get defaults:
    - `supported`/`suggestedMajor`: `mcVersionAtLeast('1.20.5', mc)` → `['>=21.x',21]`; else `'1.17'` → `['>=17.x',17]`; else `['8.x',8]`.
    - `distribution`: `CORRETTO` on darwin, else `TEMURIN`.
- `mcVersionAtLeast(desired, actual)`: split both on '.', pad `actual` with '0', compare with `parseInt` piece by piece. Equal returns true.

**HeliosModule**
- `rawModule` fields: `id`, `name`, `type`, `required{value,def}`, `artifact{path,...}`, `subModules`.
- `required`: missing → `{value:true, def:true}`; each field defaults to true.
- `mavenComponents` comes from `ID_REGEX = /([^@:]+):([^@:]+):?([^@:]+)?:?(?:([^@:]+))?:?(?:@{1}([^@:]+))?/`, giving group/artifact/version/classifier/extension (extension defaults to 'jar'). It is null for `File` with `artifact.path`, and for `VersionManifest`. Anything else that is not a maven id throws.
- `getVersionlessMavenIdentifier()` = `group:artifact` plus `:classifier` when present.
- `subModules`: always an array.
- `localPath` uses commonDir/instanceDir (`libraries`, `modstore`, `mods/fabric`, `instances/<serverId>`). This module set does not need it.

**Type strings:** Library, ForgeHosted, Forge, Fabric, LiteLoader, ForgeMod, FabricMod, LiteMod, File, VersionManifest.

**distribution.json fields actually read**
- `servers[]`: `id`, `name`, `description`, `minecraftVersion`, `version`, `icon`, `background`, `address`, `mainServer`, `mobile`, `modules[]`, `modrinth.blocked`, `curseforge.blocked`.
- `servers[].javaOptions`: `supported`, `suggestedMajor`, `distribution`, `platformOptions[{platform, architecture, distribution, supported, suggestedMajor}]`, `ram{minimum, recommended}` (both in MB).

## 3. javadefaults.js (48 lines)

- `requiredJava(mc)` (15): `major = parseInt(String(mc ?? '').split('.')[0])`. If it is an integer ≥ 26, return `{supported:'>=25.x', suggestedMajor:25}` as a fresh object; otherwise null.
  - Note: JS `parseInt` takes a leading-digit prefix, so `"26abc"` gives 26.
- `hasExplicitJava(jo)` (23): `jo != null && (jo.supported != null || jo.suggestedMajor != null || (Array.isArray(jo.platformOptions) && jo.platformOptions.length > 0))`.
- `apply(distro)` (37): for each server where `!hasExplicitJava(rawServer.javaOptions)` and `requiredJava` is non-null, merge `{supported, suggestedMajor}` into `effectiveJavaOptions` (distribution is kept). Returns the same distro. Null-safe and idempotent.
- Note: `javaOptions: {ram: ...}` alone is not "explicit".

## 4. core/distrosync.js (246 lines)

`OPTIONAL_TYPES = {ForgeMod, LiteMod, LiteLoader, FabricMod}`. `isPackMod(m)` = `rawModule.type` is in that set.

Config shape in `config.json`: `modConfigurations: [{id: configKey, mods: {<versionlessId>: bool | {value?: bool, mods: {...}}}}]`.

**Pure functions**
- **`scanOptionalSubModules(mdls, origin)`** (20). For each pack-mod child:
  - Optional child: `mods[id] = scan(child.subModules, child)`.
  - Required child with subs: recurse, and keep the result only if it is an object.
  - Then: if `mods` is non-empty, return `{mods}`, and if `origin` is optional also set `value = origin.def`. Otherwise return `origin.getRequired().def` as a bool.
- **`mergeModConfiguration(o, n, nReq=false)`** (50):

  | old `o` | new `n` | result |
  |---|---|---|
  | bool | bool | `o` |
  | bool | object | set `n.value = o` (unless nReq), return `n` |
  | object | bool | `o.value`, or `true` if `o.value` is undefined |
  | object | object | set `n.value = o.value ?? true` (unless nReq); for each key in `n.mods` with `o.mods?.[k] != null`, set `n.mods[k] = merge(o.mods[k], n.mods[k])` (nReq=false); return `n` |
  | anything else | — | `n` |

- **`resolveModConfiguration(mdls, modsOld)`** (80). For top-level pack mods:
  - Optional: `v = scan(subs, mdl)`. Use `v` if `modsOld?.[id] == null`, else `merge(old, v, false)`.
  - Required with `subModules.length > 0`: `v = scan`. Only if `v` is an object: use `v`, or `merge(old, v, true)`.
- **`packModValue(conf, id, required)`** (104):
  - `conf?.[id] == null` → `Boolean(required.def)`.
  - bool → itself.
  - object → `value !== undefined ? Boolean(value) : true`.
  - otherwise → `def`.
- **`packModTree(mdls, conf, ids=[], parentActive=true)`** (124). Returns pack mods only, one node per mod:
  - `{id, path: [...ids, id], name: rawModule.name ?? id, version: mavenComponents?.version ?? '', required: Boolean(req.value), enabled, available: parentActive, children}`.
  - `enabled = req.value ? true : packModValue(conf, id, req)`.
  - `children` recurse with `conf = conf[id]` if it is an object, using `conf[id].mods ?? {}`, else `{}`; `active = parentActive && enabled`.
- **`countPackMods(tree)`**: recursive node count (`1 + children`).
- **`setPackModValue(cfg, ids, enabled)`** (158): walk `cfg.mods` along `ids[0..-1]`.
  - A missing or non-object level becomes `{value: level[id] ?? true, mods: {}}`.
  - An object level without `mods` gets `mods = {}`.
  - At the last id: if it is an object, set `.value = enabled`; else assign the bool.

**Config-bound functions** (each calls `ConfigManager.save()`)
- **`syncModConfigurations(distro)`** (186):
  1. `ProfileManager.ensureServers(ids)`, which also saves.
  2. Rebuild for every server and every config key: `{id: key, mods: resolve(serv.modules, getModConfiguration(key)?.mods ?? null)}`.
  3. **Replace** the whole `modConfigurations` array, so keys not in the distro are dropped.
- **`ensureJavaSettings(distro)`** (200): `ensureJavaConfig(key, serv.effectiveJavaOptions, rawServer.javaOptions?.ram)` for every key.
- **`syncDistribution(d)`** (212): `ConfigManager.migrateServerIds(ids)`, then `syncModConfigurations`, then `ensureJavaSettings`. **⚠ It writes config.json, and migrateServerIds renames folders in `<data>/instances`.**
- **`getPackMods(serv, key)`**: `packModTree(serv.modules, getModConfiguration(key)?.mods ?? {})`.
- **`setPackModEnabled(key, ids, enabled)`**: `cfg = getModConfiguration(key) ?? {id: key, mods: {}}`, then `setPackModValue`, then `setModConfiguration`, then save.

## 5. profiles.js (179 lines, pure plus file copy)

**Constants:** `DEFAULT_ID = 'padrao'`, `DEFAULT_NAME = 'Padrão'`, `ICONS = ['espada','escudo','machado','arco','picareta','livro','pocao','coroa']`, `PROFILES_DIR = '.perfis'`, `ID_PATTERN = /^[0-9a-f]{8}$/`, `SETTINGS_FILES = ['options.txt','optionsof.txt','optionsshaders.txt','config']`, `SKIP_ON_COPY = {logs, crash-reports}`.

**Store** (`config.profiles`): `{ "<serverId>": { selected, list: [{id, name, icon, created: ISO}] } }`.

**Functions**
- `configKey(s, p)` (28): `p === 'padrao' ? s : `${s}@${p}``.
- `instanceRoot(dir, p)` (34): `dir` for padrao, else `dir/.perfis/<p>`.
- `gameDir(dir, s, p)`: `instanceRoot/<s>`.
- **`ensureServer(store, s, now)`** (42), mutates the store:
  1. A missing, non-object or array entry becomes `{selected: 'padrao', list: []}`.
  2. A non-array `list` becomes `[]`.
  3. Filter `list` to non-null objects whose string `id` is `'padrao'` or matches `ID_PATTERN`.
  4. If there is no padrao, **unshift** `{id: 'padrao', name: 'Padrão', icon: 'espada', created: now.toISOString()}`.
  5. If `selected` is not in the list, set it to padrao.
- `listProfiles`, `getProfile` (or null), `getSelected`, `select`: all call ensureServer. `select` throws `Unknown profile ${p} for ${s}`.
- `validateName(n)` (87): `String(n ?? '').trim()`, 1–32 characters, else null. JS length counts UTF-16 units.
- `newId()`: 4 random bytes as hex.
- **`createProfile(store, s, {name, icon}, {id = newId(), now})`** (108):
  - Invalid name throws `'Invalid profile name'`.
  - An id that already exists in **any** server's list throws `` `Duplicate profile id ${id}` ``. This check skips malformed entries.
  - An unknown icon becomes `ICONS[0]`.
  - Pushes to the list and returns the profile.
- `updateProfile(store, s, p, {name, icon})` (121):
  - Unknown profile throws.
  - If `name !== undefined`, validate it; invalid throws.
  - The icon is set only if it is known; unknown icons are silently ignored.
- `removeProfile` (139): `'padrao'` throws `'The default profile cannot be removed'`; unknown throws. Splice it out; if it was selected, `selected` becomes padrao.
- `copySettingsFiles(src, dst)` (157): `ensureDir(dst)`, then copy each SETTINGS_FILE (the `config` dir recursively) if it exists, overwriting.
- `copyGameDir(src, dst)` (170): `ensureDir(dst)`. If src is missing, return. Otherwise copy recursively, skipping entries whose first relative path component is `logs` or `crash-reports`.

## 6. profilemanager.js (151 lines, renderer, bound to ConfigManager)

**Re-exports and lookups**
- Re-exports `DEFAULT_ID`, `ICONS`, `validateName`.
- `ensureServers(ids)` (20): ensureServer for each id, then **save**.
- `list`, `get`, `getSelected(serverId = selectedServer)`.
- `select` (39): **saves**.
- `configKey`.
- `configKeys(serverId)` (48): `list(serverId).map(configKey)`, in list order; padrao is first.
- `getSelectedConfigKey`.
- `getInstanceRoot(p)`, `getGameDir(s, p)`, `getSelectedGameDir`: relative to `<data>/instances`.

**Writing operations** (⚠ all write to the data dir or config)
- **`create(s, {name, icon, copyFrom})`** (74):
  1. Validate `copyFrom`.
  2. `Profiles.createProfile`.
  3. `copyProfileConfig(configKey(s, copyFrom ?? 'padrao'), dstKey)`.
  4. If `copyFrom` is set: `copySettingsFiles` between the two gameDirs.
  5. On error, roll back: remove the profile, `removeProfileConfig`, `fs.remove(instanceRoot)`, rethrow.
  6. Save.
- **`duplicate(s, p)`** (98): name is `` `${src.name} (cópia)`.slice(0,32) ``, same icon. Then `copyProfileConfig` + `copyGameDir`, with the same rollback.
- `update` (119): saves.
- **`remove(s, p)`** (130):
  - Guards: not padrao; profile exists; `dirname(resolve(root)) === resolve(<inst>/.perfis)` and `basename === p`, else throws `Refusing to trash`.
  - If the folder exists, call IPC `SHELL_OPCODE.TRASH_ITEM` (sends it to the OS trash). If `!res.result`, throw `res.error`.
  - Then remove the profile and its config, and save.

## 7. profileicons.js (48 lines)

- `PATHS`: SVG path strings per icon. They are exact strings at lines 7-14; copy them verbatim.
- `LABELS`: Espada, Escudo, Machado, Arco, Picareta, Livro, Poção, Coroa.
- `svg(name)` builds `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="..."/></svg>`. Unknown names use the espada path.
- electron.ts `profileIcons()` (491) returns `[{name, label, svg: outerHTML}]`. In Rust this can be a static string, since the attribute order is fixed.

## 8. servermigration.js (127 lines) ⚠ renames and writes in `<data>/instances`

- `VERSIONED = /^(.+)-(\d+(?:\.\d+)*)$/`.
- `VERSION_FILE = '.versao-minecraft'`.
- `compareVersions`: numeric, piece by piece, missing pieces count as 0.
- `nextFree(base)`: `base`, then `base-2`, `base-3`, … until one does not exist.

**`migrateVersionedIds(config, serverIds, instanceDir)`** (60), for each `to` in serverIds:
1. **Skip** if `<inst>/<to>/.versao-minecraft` exists, OR `store[to].list` has any non-padrao profile. `store = config.profiles ?? {}`.
2. Pick `from` among the store keys where:
   - VERSIONED matches with group 1 `=== to`;
   - the key is not itself in serverIds;
   - some profile of it has an existing gameDir (`listProfiles` normalizes as a side effect).
   Take the one with the highest version (sort descending, take `[0]`). If there is none, continue.
3. If `<inst>/<to>` exists, rename it aside to `nextFree('<target>.antes-da-migracao')`.
4. For each profile, if `src` exists and `dst` does not: `renameSync(src, dst)`.
5. If anything throws, undo the moved renames in reverse, rename the aside folder back, and rethrow.
6. Re-key the config for each profile (`oldKey` → `newKey` via configKey):
   - rename the key in `javaConfig` and `gameConfig`;
   - `modConfigurations`: drop entries with `id === newKey`, then map `oldKey` to `newKey`.
7. `store[to] = store[from]`; delete `store[from]`.
8. If `selectedServer === from`, set it to `to`.
9. For each moved dst, write VERSION_FILE containing the version suffix (`from.m[2]`) with flag `wx`, ignoring errors.
10. Push `{from, to}`.

**Returns** the list of moves.

`ConfigManager.migrateServerIds(ids)` (306) wraps this:
- On success with any moves, it saves.
- Exceptions are caught and logged as a warning, so a failure retries on the next load.

## 9. core/gamesettings.js (68 lines)

- `ramString(gb)` (12): integer → `` `${gb}G` ``; else `` `${Math.round(gb*1024)}M` ``.
- `parseRam(v, fb)` (17): match `/^(\d+(?:\.\d+)?)([MG])$/i` against `String(v ?? '')`. Fail → `fb`. `G` → n. `M` → `Math.round(n/512)/2` (rounds to 0.5 GB).
- **`ramBounds(servers, C, totalMem)`** (34):
  - `rams` = `javaOptions?.ram` of each server.
  - `max = max(1, C.getAbsoluteMaxRAM())`.
  - `min = min(max, max(1, ...rams.map(C.getAbsoluteMinRAM)))`.
  - `recommended = max(min, ...rams.map(r => r?.recommended != null ? round(r.recommended/512)/2 : 0))`.
  - Returns `{min, max, recommended: min(max, recommended), system: floor(totalMem/GiB)}`.
- **`apply(distro, C, P)`** (50): `gb = C.getGlobalMaxRAM()`. For each server and each `P.configKeys(id)`:
  1. `C.ensureJavaConfig(key, eff, ram)`.
  2. If `gb != null`: `v = ramString(max(gb, C.getAbsoluteMinRAM(ram)))`, then `setMaxRAM(key, v)` and `setMinRAM(key, v)`.
  3. `setProfileGameWidth/Height/Fullscreen(key, global width/height/fullscreen)`.

  It does not save; the caller does.

## 10. configmanager.js relevant parts

- `getAbsoluteMinRAM(ram)` (49): `ram?.minimum != null ? minimum/1024 : (totalmem >= 6 GiB ? 3 : 2)`.
- `getAbsoluteMaxRAM()` (59): `g = mem - 16GiB`; `floor((mem - (g > 0 ? parseInt(g/8) + 16GiB/4 : mem/4)) / GiB)`.
- `resolveSelectedRAM(ram)` (65): `recommended != null ? `${recommended}M`` : (mem >= 8 GiB ? '4G' : mem >= 6 GiB ? '3G' : '2G')`.
- **DEFAULT_CONFIG** (81-116):
  - `settings.game`: `{resWidth: 1280, resHeight: 720, fullscreen: false, autoConnectServer: false, hideLauncherWhilePlaying: true, launcherOnPlay: null, maxRAM: null}`.
  - `settings.launcher`: `{allowPrerelease: false, discordPresence: true, dataDirectory, language: null, maximized: false}`.
  - Top level: `newsCache`, `clientToken`, `selectedServer: null`, `selectedAccount`, `authenticationDatabase: {}`, `modConfigurations: []`, `javaConfig: {}`, `gameConfig: {}`, `profiles: {}`, `notificationsSeen: []`.
- `save()` (125): write `config.json.tmp` (JSON, 4-space indent), then rename. **⚠ writes.**
- `load()` (138):
  - No file: if the legacy file exists, move it in; otherwise write the defaults.
  - Parse error (`SyntaxError`): copy to `.corrupt`, reset to defaults.
  - Other read errors: rethrow.
  - Then `validateKeySet` (fills missing keys recursively; skips arrays and the blacklist `authenticationDatabase`, `javaConfig`) and legacy data-dir migration, then **save**.
- `getSelectedServer` / `setSelectedServer` (343/352). Bug: `getSelectedServer(true)` returns `DEFAULT_CONFIG.clientToken`.
- `get/setModConfiguration(s)` (520-564): lookup by `id`; the setter replaces in place or pushes.
- **`javaConfig[key] = {minRAM, maxRAM, executable: null}`**.
  - `ensureJavaConfig(key, eff, ram)` (600): only if the key is absent (hasOwnProperty), set both RAM values to `resolveSelectedRAM(ram)`. The 8 and 17 branches are identical.
  - `get/setMinRAM`, `get/setMaxRAM`, `get/setJavaExecutable` (614-673) do no null checks; they throw if the key is missing.
- `isManagedJava(exec, platform)` (682): null → false. `norm` = `path.resolve`, lowercased on win32. Test `norm(exec).startsWith(norm(<data>/runtime) + sep)`.
- `validateGameWidth/Height` (715/745): `parseInt` gives an integer ≥ 0.
- **`gameConfig[key] = {resWidth, resHeight, fullscreen}`**, created lazily from the global values by `gameConfigFor` (856).
  - `setProfileGameWidth/Height` use `parseInt`.
- `getProfiles()` (852) returns `config.profiles`.
- `getGlobalMaxRAM()` (981): `settings.game.maxRAM` if it is a number > 0, else null.
- `getJavaConfigKeys()` (994): `Object.keys(javaConfig)`.
- `copyProfileConfig(src, dst)` (1027): deep copy of javaConfig (if present), gameConfig (or the global values) and the modConfiguration (if present, with `id = dst`).
- `removeProfileConfig(key)` (1046): delete the three entries.

## 11. ui/src/backend/electron.ts

- **Module state** (73-76): `distro`; `instCache` (the instances cache).
- **Instance boundary (Phase 5):**
  - Instance ids match `isInst(id)` = `Instancias.isId` = `/^inst-[0-9a-f]{8}$/` (instancias.js:5).
  - `selectedInstance` is kept in **localStorage** `'oblyvium.instancia'`, not config.json.
  - Instance-only code: `loadInstances` (113), `mapInstance` (141), `mapInstanceSettings` (164), `inst()`, and the `isInst` branches in `servers` / `selectServer` / `profiles` / `selectedProfileId` / `selectProfile` / `gameDir`.
  - Everything else is official-server logic.
- **`server(id)`** (212): `distro?.getServerById`, else UserError 'Servidor não encontrado'.
- **`mapServer(s)`** (218) returns `ServerInfo`:
  - `id`; `name = raw.name ?? id`.
  - `description`: `''` if it matches `/\bRunning Minecraft\b/i`, else the text with tags stripped (`/<[^>]+>/g`) and trimmed.
  - `mcVersion`, `version` (default `''`).
  - `loader`: the first module whose type is Forge/ForgeHosted gives 'Forge', Fabric gives 'Fabric', otherwise 'Vanilla'. This comes from `Modrinth.getServerTarget`, modrinth.js:87.
  - `icon`: only if it matches `/^(https?|file):/`, else null.
  - `background`: only if it matches `/^https?:/`, else null.
  - `address ?? null`; `main = Boolean(mainServer)`.
  - `scene = sceneFor(id, main)` (201):
    - main → 'arcane';
    - otherwise `h = 7`; for each UTF-16 unit, `h = (h*31 + c) >>> 0`;
    - pick `SCENES[1 + h % 5]` from `['arcane','ember','tide','grove','dusk','frost']`.
  - `packModCount = countPackMods(packModTree(modules, {}))`.
  - `kind: 'official'`.
  - `group`: `'Vulkan'` if `id.toLowerCase()` contains 'vulkan', else `'OpenGL'`.
- **`sync(d)`** (242): `DistroSync.syncDistribution(d)`, then `GameSettingsCore.apply(d, CM, PM)`, then `save()`.
- **`waitDistributionIndex`** (339): resolves with the first of three sources:
  - `window.distributionIndexResult` if it is already boolean;
  - IPC once `'distributionIndexDone'`;
  - a 100 ms poll of that variable. The interval is only cleared on the poll path.
- **IPC pieces:**
  - preloader.js:32-67: `ConfigManager.load()`, set commonDir/instanceDir, then `getDistribution()`.
  - `onDistroLoad`:
    - `migrateServerIds`;
    - if `selectedServer` is null or not found, `setSelectedServer(getMainServer().id)` and save;
    - set `window.distributionIndexResult = data != null`;
    - `ipcRenderer.send('distributionIndexDone', bool)`.
  - index.js:128 echoes `distributionIndexDone` back to the sender.
- **`boot()`** (427):
  1. Wait. If `!ok`, return `{ok: false, message: 'Não foi possível carregar a lista de servidores. Verifique a conexão e abra o launcher de novo.'}`.
  2. `distro = getDistribution()` (cached), then `sync`.
  3. loadInstances; maximize if saved; auto-updater if not dev; presence.
  4. Return `{ok: true, firstLaunch: isFirstLaunch() || no auth accounts}`.
- **`refreshDistribution()`** (441): `refreshDistributionOrFallback`, then `sync`. launchservice.js:293 also refreshes and runs `syncDistribution` before launch.
- **`servers()`** (446): servers excluding `id === 'SELECT'` and any with `rawServer.mobile != null`, mapped, then the instances appended.
- **`selectedServerId()`**: `selectedInstance ?? selectedServer ?? null`.
- **`selectServer(id)`**: validates via `server()`, clears the instance, `setSelectedServer`, **save**, presence.
- **Profile commands** (464-496):
  - `profiles`: `list` mapped to `{id, name, icon, created ?? null, isDefault}`.
  - `selectedProfileId`.
  - `selectProfile`: throws UserError 'Jogo aberto' if launch is busy or running.
  - `updateProfile`.
  - `removeProfile`: same running guard; errors go through `asUserError`.
  - `profileIcons`.
  - `validateProfileName`: returns `'Use de 1 a 32 caracteres.'` or null.
  - No create/duplicate is wired in electron.ts.
- **`profileSettings(s, p)`** (1294): `ensureJavaConfig(key, ...)` (it mutates but does not save), then `{javaPath: isManagedJava(exec) ? exec : null, javaSupported: eff?.supported ?? ''}`.
- **`gameSettings()`** (1301):
  - `b = ramBounds(filtered servers)`; `current = getGlobalMaxRAM()`.
  - `fallback`: if there is a selected server, `parseRam(javaConfigKeys.includes(sel) ? getMaxRAM(sel) : null, b.recommended)`; else `b.recommended`.
  - `maxRamGB = clamp(current ?? fallback, b.min, b.max)`.
  - Also returns `ramMinGB`, `ramMaxGB`, `ramRecommendedGB`, `systemRamGB`, and the global `width`, `height`, `fullscreen`.
- **`setGameSetting(key, v)`** (1319):
  - `maxRamGB` → `setGlobalMaxRAM(Number(v))`.
  - `width`/`height` are applied only if they pass validation.
  - `fullscreen` → `Boolean(v)`.
  - Then `if (distro) GameSettingsCore.apply(...)`, then **save**.

## 12. Tests (node:test)

### distrosync.test.js

Fake `mod(id, {required = true, def = true, type = ForgeMod, subs = [], name = id})`: version '1.0.0'; `getRequired = {value: required, def}`.

1. **resolveModConfiguration lista só mods opcionais**: `[core(req), map(opt, def false), lib(type Library)]`, null → `{'a:map': false}`.
2. **mantém a escolha anterior**: `[map(opt, def false)]` with old `{'a:map': true}` → `{'a:map': true}`.
3. **inclui submódulos opcionais de um mod obrigatório**: `core(req, subs [extra(opt, def true)])` → `{'a:core': {mods: {'a:extra': true}}}`. Note there is no `value` key.
4. **packModTree**: `opt(opt, def true, subs [child(opt, def true)])`, conf `{'a:opt': {value: false, mods: {'a:child': true}}}`.
   - `tree[0]`: enabled false, required false.
   - child: available false, path `['a:opt','a:child']`.
   - `countPackMods` = 2.
5. **packModValue**:
   - `({}, 'x', {def: true})` → true
   - `({x: false}, …)` → false
   - `({x: {mods: {}}}, 'x', {def: false})` → true
   - `({x: {value: false}}, 'x', {def: true})` → false
6. **setPackModValue**:
   - `cfg = {mods: {'a:opt': true}}`; set `['a:opt','a:child']` to false → `mods` = `{'a:opt': {value: true, mods: {'a:child': false}}}`.
   - Then set `['a:opt']` to false → `.value` false.

### javadefaults.test.js

Helper: `server(mc, javaOptions, effective = {supported: '>=21.x', suggestedMajor: 21, distribution: 'TEMURIN'})`.

1. `requiredJava` of '26.1', '26.2', '27' each → `{'>=25.x', 25}`.
2. '1.21.4', '1.20.1', '1.12.2', '1.7.10', undefined, 'snapshot' → null.
3. **apply**:
   - 26.2 → `{supported: '>=25.x', suggestedMajor: 25, distribution: 'TEMURIN'}`.
   - 1.20.1 with effective `{>=17.x, 17, TEMURIN}` stays unchanged.
4. **apply respeita javaOptions explícito**:
   - Explicit `{>=26.x, 26}` keeps 26.
   - `platformOptions: [{win32, 24}]` keeps effective 21.
5. `apply(null)` → null. Applying twice still gives 25.

### profiles.test.js

`NOW = 2026-10-14T19:00:00Z`.

**ensureServer**
1. Empty store → selected padrao; list `[{padrao, Padrão, espada, NOW}]`.
2. `{selected: 'sumiu', list: []}` → selected padrao, `list[0]` is padrao.
3. `{}` entry → ids `['padrao']`.
4. `{list: null}` → same.
5. `'corrompido'` string → same.
6. `[]` array → same, and it survives a JSON round trip.
7. List `[null, 'x', padrao]` → `['padrao']`.
8. Ids `padrao, '', '..', '../..', 'ABC', 'a1b2c3d4'` with selected '..' → `['padrao','a1b2c3d4']`, selected padrao.
9. Called twice with a later date → length 1, original `created` kept.

**Keys and paths**

10. **configKey**: `('oblyvium','padrao')` → 'oblyvium'; `a1b2c3d4` → 'oblyvium@a1b2c3d4'.
11. **Paths**, with `inst = C:/dados/instances`:
    - `gameDir(padrao)` = `inst/oblyvium`;
    - `instanceRoot(a1b2c3d4)` = `inst/.perfis/a1b2c3d4`;
    - `gameDir` = `…/a1b2c3d4/oblyvium`.

**createProfile**

12. name `'  Leve  '`, icon `'nao-existe'`, id `a1b2c3d4` → `{a1b2c3d4, 'Leve', 'espada', NOW}`; list length 2. Name `'   '` and 33 'x' both throw /Invalid profile name/.
13. Same id twice on the same server throws /Duplicate profile id a1b2c3d4/.
14. Same id on another server ('outro-servidor') throws the same.

**select, update, remove**

15. Select a1b2c3d4 → getSelected name 'Leve'. Update `{name: 'Completo', icon: 'coroa'}` is reflected. Select 'nao-existe' throws /Unknown profile/.
16. updateProfile with name `'   '` throws /Invalid profile name/.
17. updateProfile with an unknown icon keeps 'livro'.
18. getProfile of an unknown id → null.
19. removeProfile of padrao throws /cannot be removed/. Removing a selected a1b2c3d4 sets selected to padrao, length 1.
20. removeProfile of an unknown id throws /Unknown profile/.

**File copies** (tempdir)

21. **copySettingsFiles**: src has `options.txt` (exact content `'key_key.jump:key.keyboard.space\n'`), `config/jei.toml`, `mods/x.jar` → options copied verbatim, config copied, mods not copied.
22. Missing src → does not reject.
23. **copyGameDir**: `mods/x.jar` and `saves/Mundo/level.dat` copied; `logs/` and `crash-reports/` skipped.
24. Missing src → dst exists afterwards.

### servermigration.test.js

`PERFIL = 'a1b2c3d4'`. `profiles(...ids)` = `{selected: last, list: [{id, name: id, icon: 'espada', created: ''}]}`. Every file has content 'x'.

1. **Full migration**:
   - Files: `oblyvium-26.2/mods/velho.jar`, `oblyvium-26.3/mods/meu.jar`, `oblyvium-26.3/saves/mundo/level.dat`, `.perfis/PERFIL/oblyvium-26.3/options.txt`.
   - Config:
     - `selectedServer: 'oblyvium-26.3'`
     - `profiles: {'oblyvium-26.2': [padrao], 'oblyvium-26.3': [padrao, PERFIL]}`
     - `javaConfig: {'oblyvium-26.3': {maxRAM: '6G'}, 'oblyvium-26.3@PERFIL': {maxRAM: '8G'}}`
     - `gameConfig: {'oblyvium-26.3': {fullscreen: true}}`
     - `modConfigurations: [{id: 'oblyvium-26.3', mods: {x: false}}, {id: 'oblyvium', mods: {}}]`
   - serverIds `['oblyvium','oblyviumleve']` → `[{from: 'oblyvium-26.3', to: 'oblyvium'}]`.
   - Files moved; 26.2 untouched; `oblyvium/.versao-minecraft` = '26.3'.
   - Config after:
     - selectedServer 'oblyvium'
     - profiles.oblyvium ids `[padrao, PERFIL]`; the old key removed
     - javaConfig `{oblyvium: 6G, 'oblyvium@PERFIL': 8G}`
     - gameConfig `{oblyvium: {fullscreen: true}}`
     - modConfigurations `[{id: 'oblyvium', mods: {x: false}}]`
   - A second run → `[]`.
2. **Skips**:
   - `oblyvium/.versao-minecraft` exists → `[]`.
   - serverIds `['oblyvium-26.3']` → `[]` (the versioned id is still in the distro).
   - The jar stays in place.
3. **Old-launcher folder**:
   - Files: `oblyvium-26.3/mods/meu.jar`, `oblyvium/options.txt`, `oblyvium.antes-da-migracao/x`; both store entries are `[padrao]`.
   - Result: migrated; `oblyvium.antes-da-migracao-2/options.txt` exists; VERSION_FILE = '26.3'; a rerun gives `[]`.
4. **Only `oblyvium-26.2/mods/meu.jar` on disk** (store has 26.2 and 26.3) → from 26.2; VERSION_FILE = '26.2'.

### gamesettings.test.js

- `fakeConfig(globalRam)`:
  - `getAbsoluteMinRAM = r => r?.minimum != null ? r.minimum/1024 : 2`;
  - `getAbsoluteMaxRAM = 12`;
  - `ensureJavaConfig` sets `{maxRAM: '3G', minRAM: '3G'}` if absent;
  - width 1600, height 900, fullscreen true.
- `configKeys`: `'a'` → `['a','a@1234abcd']`; otherwise `[id]`.
- distro: `a` has ram `{min 2048, rec 4096}`; `b` has `{6144, 8192}`.

1. `ramString(4)` → '4G'; `ramString(4.5)` → '4608M'.
2. `parseRam`: `'6G', 0` → 6; `'4608M', 0` → 4.5; `'lixo', 3` → 3; `null, 3` → 3.
3. **apply with gb = 4**: java keys `[a, a@1234abcd, b]`; `a.maxRAM` '4G'; `a@….minRAM` '4G'; `game.b = {w: 1600, h: 900, f: true}`.
4. **gb = 4**: `b.maxRAM` = '6G' (raised to the server minimum).
5. **gb = null**: `a.maxRAM` stays '3G'; `game.a.w` = 1600.
6. **ramBounds** with totalMem 16 GiB → `{min: 6, max: 12, recommended: 8, system: 16}`.

## Data-dir writes to block until Phase 3 (⚠)

**Folders in `<data>/instances`:**
- `servermigration.migrateVersionedIds`: renames, plus the VERSION_FILE write.
- `profilemanager.create` / `duplicate` / `remove`: copy and trash.
- `profiles.copySettingsFiles` / `copyGameDir`.

**config.json (launcher dir, not `.OblyviumLauncher` unless the legacy file is moved in):**
- `ConfigManager.save`, called from: `ensureServers`, `select`, `update`, `syncModConfigurations`, `ensureJavaSettings`, `setPackModEnabled`, `migrateServerIds`, `selectServer`, `setGameSetting`, `sync`, and preloader's default-server pick.
- `load()` also saves (and may move the legacy config out of the data dir).

**Other launcher-dir write:** `DistributionAPI.writeDistributionToDisk`, which writes `<launcherDir>/distribution.json` after each successful remote pull.

**Read-only safe:** `getDistribution` without writing to disk, `mapServer`, `packModTree`, `ramBounds`, `parseRam`, `isManagedJava`, and the pure functions in profiles.js run on a copy of the store.

---
I did not check launchservice/ProcessBuilder's own use of modConfigurations, the Instancias module internals (Phase 5), or exact JS `parseInt` edge cases in `requiredJava` against a Rust parser.
Risk: in Electron, `syncDistribution` already saves config and moves folders on every boot and refresh. To keep the Tauri build read-only, the Rust port has to separate the in-memory changes from persisting them.

## Ícones de perfil (app/assets/js/profileicons.js)

```js
const PATHS = {
    espada: 'M20 4 9 15M6.5 12.5l5 5M4 20l4-4M16 4h4v4',
    escudo: 'M12 3l7 3v5c0 4.5-3 8-7 10-4-2-7-5.5-7-10V6l7-3z',
    machado: 'M5 20 15 10M13 6c2-3 6-3 7-2s1 5-2 7l-5-5z',
    arco: 'M6 3c8 3 12 7 15 15M6 3l15 15M3 21l9-9M3 21h4M3 21v-4',
    picareta: 'M3 9c5-5 13-5 18 0M12 6 6 21',
    livro: 'M5 4.5A1.5 1.5 0 0 1 6.5 3H19v15H6.5A1.5 1.5 0 0 0 5 19.5zM5 19.5A1.5 1.5 0 0 0 6.5 21H19',
    pocao: 'M10 3h4M10 3v5l-5 9a3 3 0 0 0 2.6 4h8.8a3 3 0 0 0 2.6-4l-5-9V3M7.5 14h9',
    coroa: 'M3 18h18M4 18 3 7l5 4 4-6 4 6 5-4-1 11'
}
const LABELS = { espada: 'Espada', escudo: 'Escudo', machado: 'Machado', arco: 'Arco', picareta: 'Picareta', livro: 'Livro', pocao: 'Poção', coroa: 'Coroa' }
```

SVG: `viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"`; nome desconhecido usa o path de espada.
