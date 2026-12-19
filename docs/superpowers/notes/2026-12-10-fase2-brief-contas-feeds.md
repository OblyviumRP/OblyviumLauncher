# Fase 2 — levantamento: contas, status, notícias, notificações e novidades (5.4.2)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. Paths below are relative to it. I read everything listed and changed nothing.

# 1. Accounts

## Constants and IPC (`app/assets/js/ipcconstants.js`)
- **Azure client id:** `AZURE_CLIENT_ID = '11153cff-935f-46ae-a84c-5481276db0e7'` at line 4. It is the public app id, hard-coded in source.
- **Opcodes:** `MSFT_AUTH_OPEN_LOGIN`, `MSFT_AUTH_OPEN_LOGOUT`, `MSFT_AUTH_REPLY_LOGIN`, `MSFT_AUTH_REPLY_LOGOUT`.
- **Reply types:** `MSFT_AUTH_REPLY_SUCCESS` and `MSFT_AUTH_REPLY_ERROR`.
- **Errors:** `MSFT_AUTH_ERR_ALREADY_OPEN` and `MSFT_AUTH_ERR_NOT_FINISHED`.

## Login and logout windows (`index.js:219-326`) — these open extra windows
- **Login window** (`index.js:226`):
  - Size and look: a framed `BrowserWindow`, 520x600, background `#222222`, menu removed, title from `index.microsoftLoginTitle` ("Login Microsoft").
  - If the window is already open, it replies `ERROR, ALREADY_OPEN`.
  - It loads (line 270):
    `https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id=<AZURE_CLIENT_ID>&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri=https://login.microsoftonline.com/common/oauth2/nativeclient`
  - **Redirect capture:** on `did-navigate`, if the URI starts with `https://login.microsoftonline.com/common/oauth2/nativeclient?`, every query param goes into a plain map and the reply is `REPLY_LOGIN, SUCCESS, queryMap`. Then success is set and the window closes.
  - Closing the window without success replies `ERROR, NOT_FINISHED`.
  - There is no PKCE and no state param.
- **Logout window** (`index.js:277`), called with `(uuid, isLastAccount)`:
  - Same kind of window, titled "Logout Microsoft". It loads `https://login.microsoftonline.com/common/oauth2/v2.0/logout`.
  - On a `did-navigate` that starts with `https://login.microsoftonline.com/common/oauth2/v2.0/logoutsession`, it marks success. After **5000 ms** it replies `SUCCESS, uuid, isLastAccount` once and closes.
  - Closing it early: before success it replies `ERROR, NOT_FINISHED`; after success it sends the SUCCESS reply if not sent yet.
  - Its whole job is to clear the Microsoft cookies in the shared default Electron session. In Tauri the login webview's data store must be shared with, or cleared by, the logout step.

## Microsoft chain (`node_modules/helios-core/dist/microsoft/rest/MicrosoftAuth.js`, got 11.8.6)
- A `TIMEOUT = 2500` constant is declared but **never passed**, so the requests have no explicit timeout.
- The Xbox/Minecraft calls send `Content-Type` and `Accept: application/json`.

1. **Token**: `POST https://login.microsoftonline.com/consumers/oauth2/v2.0/token`, form-urlencoded.
   - Fields: `client_id`, `scope="XboxLive.signin offline_access"`, `redirect_uri=https://login.microsoftonline.com/common/oauth2/nativeclient`.
   - Plus either `code` with `grant_type=authorization_code`, or `refresh_token` with `grant_type=refresh_token`.
   - Response used: `access_token`, `refresh_token`, `expires_in`.
2. **XBL**: `POST https://user.auth.xboxlive.com/user/authenticate`
   `{"Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":"d=<msAccessToken>"},"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"}`
3. **XSTS**: `POST https://xsts.auth.xboxlive.com/xsts/authorize`
   `{"Properties":{"SandboxId":"RETAIL","UserTokens":[xbl.Token]},"RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"}`
4. **Minecraft token**: `POST https://api.minecraftservices.com/authentication/login_with_xbox`
   `{"identityToken":"XBL3.0 x=<xsts.DisplayClaims.xui[0].uhs>;<xsts.Token>"}`
   - Response used: `access_token`, `expires_in`.
5. **Profile**: `GET https://api.minecraftservices.com/minecraft/profile` with `Authorization: Bearer <mc>`. Response used: `id`, `name`.
- **Entitlements** (`/entitlements/mcstore`) is declared but commented out. It is never called.

**Error decoding** (`handleGotError` in the same file):
- HTTP 404 on the profile URL → `NO_PROFILE` (1).
- Any other HTTP error → read `body.XErr`:
  - `2148916233` → NO_XBOX_ACCOUNT
  - `2148916235` → XBL_BANNED
  - `2148916238` → UNDER_18
  - anything else → UNKNOWN (0)
- Not an HTTP error at all (network failure) → UNKNOWN.

## `app/assets/js/authmanager.js`
- **`fullMicrosoftAuthFlow(entryCode, mode)`** (`:184`). `AUTH_MODE`: FULL=0 (auth code), MS_REFRESH=1 (refresh token), MC_REFRESH=2 (reuses the existing MS access token and skips step 1).
  - Returns `{accessToken, accessTokenRaw, xbl, xsts, mcToken, mcProfile}`. `accessToken` is undefined in MC_REFRESH mode.
  - A failed step rejects with `microsoftFlowError(resp)` (`:235`), which is `{title, desc, rejected}`.
  - **`rejected` is true only when the status is 400-499 and not 429.** Network errors, 5xx and 429 give `rejected: false`.
- **`calculateExpiryDate(nowMs, expiresInS) = nowMs + (expiresInS - 10) * 1000`** (`:251`).
- **`addMicrosoftAccount(code)`** (`:262`): runs the FULL flow, then `addMicrosoftAuthAccount(...)`, then saves. Errors propagate as `{title, desc, rejected}`.
- **`validateSelected()`** (`:432`): dispatches on `type`. `microsoft` → the rule below. `offline` → always true. Anything else → the legacy Mojang path.
- **`validateSelectedMicrosoftAccount`** (`:369`):
  - If `now < expiresAt`, return true.
  - Else if `now >= microsoft.expires_at`, run MS_REFRESH with `refresh_token` and update every token.
  - Else run MC_REFRESH with `microsoft.access_token`, keep the MS fields and update only `accessToken` and `expiresAt`.
  - Each refresh saves the config.
  - **On error it returns `err.rejected !== true`.** The account is never deleted here; it only reports false.
- **`removeMicrosoftAccount(uuid)`** (`:315`): `removeAuthAccount` and save. It is also used for offline accounts.
- **Mojang code is legacy and effectively dead** (authserver): `addMojangAccount`, `removeMojangAccount` (calls invalidate first), and `validateSelectedMojangAccount`. The validate function returns `undefined` when the validate call itself fails.
- **Displayed error strings** (`app/assets/lang/en_US.toml:64-74`, `[js.auth.microsoft.error]`). Titles contain `<br>`; noProfileDesc contains an `<a>` tag.

  | Code | Title | Description |
  |---|---|---|
  | noProfile | "Erro Durante o Login:<br>Perfil Não Configurado" | "Sua conta Microsoft ainda não possui um perfil Minecraft configurado. Se você comprou o jogo recentemente ou o resgatou via Xbox Game Pass, configure seu perfil em <a href=\"https://minecraft.net/\">Minecraft.net</a>." |
  | noXboxAccount | "Erro Durante o Login:<br>Sem Conta Xbox" | "Sua conta Microsoft não possui uma conta Xbox associada." |
  | xblBanned | "Erro Durante o Login:<br>Xbox Live Indisponível" | "Sua conta Microsoft é de um país onde o Xbox Live não está disponível ou está banido." |
  | under18 | "Erro Durante o Login:<br>Aprovação Parental Necessária" | "Contas de usuários menores de 18 anos devem ser adicionadas a uma Família por um adulto." |
  | unknown | "Erro Desconhecido Durante o Login" | "Ocorreu um erro desconhecido. Consulte o console para mais detalhes." |

  - `electron.ts` `asUserError` (`:324`) runs `stripTags` (`:208`, regex `/<[^>]+>/g` then trim). So the title shown is e.g. "Erro Durante o Login:Perfil Não Configurado" — the `<br>` disappears with no space.

## Offline accounts (`app/assets/extension/offline/authmanagerOffline.js`)
- **`addOfflineAccount(name)`**:
  - UUID is `'00000000-0000-0000-0000-' + n`, where n starts at 100000000000 and goes up while that uuid already exists.
  - It calls `addMojangAuthAccount(uuid, 'anything_here', name, name)`, which also selects the account. It then mutates the stored object's `type = 'offline'`.
  - It does not save; the caller saves.
  - This is not the vanilla `OfflinePlayer:` md5 UUID.
- **`validateSelectedOfflineAccount`**: always true.

## Config (`app/assets/js/configmanager.js`)
- **Where the file lives:** `config.json` is in `launcherDir = app.getPath('userData')` (`:15`, `:45`), not in the data folder. `dataPath = <APPDATA|HOME>/.OblyviumLauncher` holds only the legacy config path. `firstLaunch = !exists(config) && !exists(legacy)` (`:47`).
- **Defaults** (`:102-115`): `newsCache {date:null, content:null, dismissed:false}`, `clientToken:null`, `selectedAccount:null`, `authenticationDatabase:{}`, `notificationsSeen:[]`. `authenticationDatabase` is exempt from key-set validation (`:200`).
- **Stored Microsoft account** (`addMicrosoftAuthAccount` `:446`, which also sets `selectedAccount = uuid`):
  `{type:'microsoft', accessToken, username:name.trim(), uuid:uuid.trim(), displayName:name.trim(), expiresAt:<ms>, microsoft:{access_token, refresh_token, expires_at:<ms>}}`
- **Stored Mojang/offline account** (`:400`): `{type:'mojang'|'offline', accessToken, username, uuid, displayName}`, all strings trimmed.
- **`updateMicrosoftAuthAccount(uuid, mcAT, msAT, msRT, msExpires, mcExpires)`** (`:424`).
- **`removeAuthAccount`** (`:473`): if the removed account was selected, select the first remaining key; if none remain, `selectedAccount = null` and `clientToken = null`. Returns a bool.
- **`setSelectedAccount`** (`:507`) is a no-op for an unknown uuid. **`getSelectedAccount`** (`:495`) is `db[selectedAccount]`.
- **Existing Rust config:** `crates/launcher-core/src/config/mod.rs` keeps the config as an untyped `serde_json::Value`, and unknown keys survive (there is a test for this). Adding accounts there fits.

## UI backend (`ui/src/backend/electron.ts`)
- **`mapAccount`** (`:261`): `{id: uuid, name: displayName ?? username, kind: 'microsoft'|'offline'|'mojang'}`. Type `AccountInfo` is at `types.ts:60`.
- **`boot`** (`:430-439`): `firstLaunch = isFirstLaunch() || no accounts`. The Tauri `boot_snapshot` (`src-tauri/src/commands.rs`) currently returns only the config `first_launch`, so it is missing the "no accounts" half.
- **`accounts()`** (`:498`): `Object.values(db)` in insertion order. **`selectedAccountId()`** returns the selected account's uuid or null. **`selectAccount(id)`** sets it and saves.
- **`validateSelectedAccount()`** (`:508`): true if nothing is selected; otherwise `validateSelected()`, and **true if it throws**. The store (`ui/src/store/launcher.ts:346`) shows the toast "A sessão de {name} expirou" when it returns false.
- **`loginMicrosoft()`** (`:516`) sends `OPEN_LOGIN`, then:

  | Reply | Result |
  |---|---|
  | `ERROR` + `NOT_FINISHED` | resolve `null` |
  | `ERROR` + `ALREADY_OPEN` | `UserError('Login já aberto', 'A janela de login da Microsoft já está aberta.')` |
  | `query.error === 'access_denied'` | resolve `null` |
  | any other `query.error` | `UserError('Erro no login da Microsoft', stripTags(error_description ?? error))` |
  | success | `addMicrosoftAccount(query.code)` → `mapAccount`; failure → `asUserError(err, 'Não foi possível entrar com a Microsoft')` |

- **`loginOffline(name)`** (`:540`): checks `/^[a-zA-Z0-9_]{3,16}$/`, else `UserError('Nome inválido', 'Use de 3 a 16 letras, números ou _.')`. Then add the account and save.
- **`logout(id)`** (`:548`):
  - Unknown id → true.
  - Microsoft: `isLast = (count === 1)`; open the logout window. SUCCESS → true; NOT_FINISHED → false and the **account is kept**; ALREADY_OPEN → `UserError('Logout já aberto', 'A janela de logout da Microsoft já está aberta.')`. On success, `removeMicrosoftAccount`.
  - Offline → `removeMicrosoftAccount`. Mojang → `removeMojangAccount`.
- **`mcToken()`** (`:402`, used by skins): requires a Microsoft account and `validateSelected()`. Its errors are 'Skins indisponíveis' / 'Sessão expirada'.

# 2. Feeds

## `serverStatus(serverId)` (`electron.ts:1338`)
- Returns null if the server is unknown or has no hostname.
- Otherwise calls `getServerStatus(47, hostname, port)` and returns `{online: players.online, max: players.max, pingMs}`. pingMs is the rounded total time, including DNS/SRV. Any error → null.
- **Host and port:** distribution `address` `"host:port"`, split on `:`; the port must be an integer or it throws. No colon → port 25565 (`helios-core/dist/common/distribution/DistributionFactory.js:63`).
- **Ping** (`node_modules/helios-core/dist/mojang/net/ServerStatusAPI.js`):
  - First an SRV lookup on `_minecraft._tcp.<host>`; if found, the first record replaces host and port.
  - TCP connect, then the handshake `[varint 0x00, varint 47, string host, u16 BE port, varint 1]` and the request `[varint 0x00]`, each with a varint length prefix.
  - Read the varint length, varint packet id (must be 0), and a varint-prefixed JSON string. Up to 5 extra reads.
  - **`socket.setTimeout(5000)`** is an inactivity timeout.
  - The response is normalized: a string `description` becomes `{text}`.
  - The handshake string length is the JS `.length`.
- No disk writes, no caching. The home page calls it per server (`ui/src/pages/home.tsx:86`).

## News (`app/assets/js/core/news.js`)
- **`fetchNews(url, client=got)`** (`:88`). The URL comes from distribution `rss` (`electron.ts:1349`).
  - Returns null if: the URL is empty or invalid, the protocol is not http(s), the request fails, the body is not a string, or **`body.length > 1048576`** (this counts characters, not bytes).
  - Request settings: timeout 4000 ms, no retry, text response.
- **`parseFeed(xml)`** (`:62`):
  - Regex over `<item ...>…</item>`, first **10** items only.
  - Title = `toText(<title>)`; items with an empty title are skipped. Title is cut to 200.
  - `date` = ISO string of `pubDate` if `Date.parse` works, else null.
  - Body = `toText(description ?? content:encoded)`. Summary is the body if ≤280; otherwise `body.slice(0,279).trimEnd() + '…'`.
  - `author` = `toText(dc:creator).slice(0,80)`.
  - `link` = `safeLink`: an http(s) URL, `URL.toString()`, else null.
  - `field()` is a case-insensitive regex `<name(\s[^>]*)?>(.*?)</name>`.
- **`toText`** (`:29`):
  1. Unwrap `<![CDATA[..]]>`, then decode entities.
  2. Remove `<script|style>…</…>` (replaced by a space).
  3. `<br>` and `</p>` become `\n`; other tags become a space.
  4. Decode entities again.
  5. Collapse `[ \t\f\v\r]+` to one space; collapse `\s*\n\s*` to `\n`; trim.
  - Entities: `amp lt gt quot apos nbsp`, plus numeric `&#..;` and `&#x..;`. A numeric entity outside 1..0x10FFFF becomes ''; an unknown named entity is left as-is.
- **`config.newsCache` is never read or written outside configmanager**, so it is effectively dead. There is no news caching; the home page calls `news()` on mount.

## Notifications (`app/assets/js/notifications.js`)
- **URL:** `FEED_URL = env OBLYVIUM_NOTIFICATIONS_URL || https://launcher.oblyvium.com.br/notifications.json`. `IMAGE_PREFIX = new URL('notifications/', FEED_URL).href`.
- **Constants:** `POLL_MS=30000`, `AUTO_DISMISS_MS=8000`, `MAX_TOASTS=3` are exported but the UI does not use them; the store polls every **5 min** (`launcher.ts:207`). `MAX_ITEMS=50`, `MAX_BODY_BYTES=256KiB`.
- **HTTP settings:** UA `OblyviumRP/OblyviumLauncher/<package.json version>` (currently 5.4.2), timeout 10 s, no retry, HTTP errors do not throw.
- **`isText(v, min, max)`**: string with **UTF-16 length** in range. In Rust use `encode_utf16().count()`.
- **`ISO_UTC`**: `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,3})?Z$`.
- **`hasUnsafeChars(v, allowNewline)`** (`:60`): rejects code points 0x00-0x1F (`\n` allowed when the flag is on), 0x7F, 0x200B, 0x200E-0x200F, 0x202A-0x202E, 0x2066-0x2069. ZWJ (200D) and ZWNJ (200C) are allowed.
- **`parseItem`** (`:85`):
  - `id` 1-64; `type` in {event, announcement, maintenance, launcher-update, modpack-update, other}.
  - `title` 1-80 and safe; `target` 1-64; `body` (default '') 0-400 and safe with newlines allowed.
  - `startsAt` and `expiresAt` must be ISO and parse, with `expires > starts`.
  - `link`, when not null/undefined, must be an object: `url` 1-2048 that parses, is **https**, and has no username/password; `label` 1-24 and safe. Output `{url: href, label}`.
  - `highlight = raw.highlight === true`.
  - `image`, when not null: requires highlight. It must be a string URL whose normalized href starts with `IMAGE_PREFIX`, and the rest must match `^[A-Za-z0-9_-]+\.(png|jpe?g|webp)$`.
  - Output: `{id, type, title, body, link, target, highlight, image, startsAtMs, expiresAtMs, sticky}`. `sticky` is true when the type is maintenance, launcher-update or modpack-update.
- **`parseFeed(data)`** (`:134`):
  - Throws unless `version === 1`, `notifications` is an array, and `generatedAt` is ISO.
  - Invalid items and duplicate ids are dropped; the first duplicate wins.
  - Everything is validated before the list is cut to 50. `dropped` counts invalid items, duplicates and the overflow past 50.
  - Returns `{generatedAtMs, items, dropped}`.
- **`feedClock({serverNowMs, fetchedAtMs}, now = performance.now())`** = `serverNowMs + (now - fetchedAtMs)`. It is monotonic; in Rust use `Instant`.
- **`pendingItems(feed, {serverId, seen, feedNowMs})`**: keep `target === 'all' || target === serverId`, then `starts <= now < expires`, then not in `seen`. Sort by `startsAtMs` ascending (stable).
- **`pruneSeen(seen, feed)`**: keep only seen ids still in the feed, in the original order.
- **`fetchFeed({etag})`** (`:199`):
  - GET with `if-none-match` when an etag exists. `fetchedAtMs = performance.now()`. `serverClockMs` = `Date.parse(headers.date)`, or null.
  - 304 → `{changed:false, clock: date ? {serverNowMs, fetchedAtMs} : null}`.
  - Any status other than 200 → throws `HTTP <code>`.
  - Byte length > 256 KiB → throws "Notifications feed is too large" **before** `JSON.parse`.
  - Then parseFeed. `serverNowMs` = the Date header, or `generatedAtMs` as fallback.
  - Returns `{changed:true, feed, etag: headers.etag ?? null, clock}`.
- **`pollFeed`** (`electron.ts:1436`). Module state: `feedEtag`, `feedCache`, `feedClock`.
  - When changed: replace the cache and etag, then `notificationsSeen = pruneSeen(...)` and **save the config**.
  - If `res.clock` is set, replace the clock (a 304 with no Date keeps the old clock).
  - All errors are swallowed.
  - Returns [] if there is no cache or no clock. Otherwise `pendingItems` with `serverId = selectedServer`, mapped to `FeedItem` (`types.ts:189`) without `target` and `expiresAtMs`.
- **`markFeedSeen(ids)`** (`:1467`): union into `notificationsSeen` and save. Persisted as the config key `notificationsSeen: string[]`; `getNotificationsSeen` returns [] if the value is not an array.

## Changelog (`app/assets/js/changelog.js`)
- **URL:** env `OBLYVIUM_CHANGELOG_URL` || `https://launcher.oblyvium.com.br/changelog.json`. Same HTTP client settings and UA as notifications.
- **Limits:** `MAX_RELEASES=100`, `MAX_BODY_BYTES=512KiB`, `CACHE_MS=5min`. `SEMVER`: `^\d{1,5}\.\d{1,5}\.\d{1,5}(-[0-9A-Za-z.-]{1,32})?$`. `LIST_ITEM`: `^\s*[-*•]\s+(.*)$`.
- **`parseRelease`** (`:30`):
  - `version` must match SEMVER (no leading `v`).
  - `title` default '', 0-80 and safe.
  - `notes` must be a string; normalize `\r\n?` to `\n`, then trim; 1-4000 and safe with newlines.
  - `publishedAt` must match the ISO **regex only** (no `Date.parse` check).
  - Returns `{version, title, notes, publishedAt}`.
- **`parseChangelog`** (`:47`): throws unless `version === 1` and `releases` is an array. `dropped` starts at the overflow past 100. It slices to 100, then drops invalid releases and duplicate versions (first wins). Returns `{releases, dropped}`.
- **`findRelease(cl, wanted)`**: strips a leading `v`, exact match, else null.
- **`noteBlocks`** (`:75`): per line, a `LIST_ITEM` line is added to the previous `ul` or starts a new one (item trimmed). Any other non-blank line becomes `{type:'p', text: trimmed}`. Blank lines are skipped. HTML stays literal text.
- **`fetchChangelog`** (`:94`):
  - Caches the promise (so in-flight calls are shared) for 5 minutes.
  - 404 → `{releases:[], dropped:0}`, and this result is cached.
  - Other non-200 statuses throw `HTTP <code>`; size > 512 KiB throws "Changelog is too large".
  - A failed read clears the cache. `resetCache()` exists for tests.
- **`changelog()`** (`electron.ts:1537`): `findRelease(log, appVersion)` → `{version, title, blocks, publishedAt}`. A missing release or any error → null.

# 3. Tests to port

## `test/authmanager.test.js`
Setup: a temp launcher dir, `@electron/remote` stubbed, config loaded. `expiredAccount()` = `addMicrosoftAuthAccount('uuid','mc','Jogador',0,'ms','refresh',0)`. The token call (`getAccessToken`) is stubbed to return `ERROR` with the given error and `UNKNOWN`.
1. "falha de rede ao renovar mantém a conta válida": network error (ENOTFOUND, no response) → `validateSelected() == true`.
2. "erro 5xx ou 429 da Microsoft mantém a conta válida": HTTPError with status 503, and separately 429 → true.
3. "token recusado pela Microsoft invalida a conta": status 400 → false.

## `test/news.test.js`
FEED has 3 items:
- Item 1: CDATA title `Evento de <b>Halloween</b>`; link `https://oblyvium.com.br/n/1`; pubDate `Fri, 24 Oct 2026 18:00:00 GMT`; `dc:creator` Staff; CDATA description `<p>Abóboras &amp; fantasmas.</p><script>alert(1)</script><img src="x" onerror="y">`.
- Item 2: title "Sem link", link `javascript:alert(1)`.
- Item 3: empty title.

Cases:
1. "parseFeed devolve só texto e ignora itens sem título": length 2. Item 0: title 'Evento de Halloween', summary 'Abóboras & fantasmas.', author 'Staff', date '2026-10-24T18:00:00.000Z', link as above.
2. "parseFeed descarta links que não são http(s)": `[1].link == null`.
3. "fetchNews devolve null sem feed, com URL inválida ou em falha": `''`, `'file:///etc/passwd'`, and a throwing client → all null.
4. "fetchNews lê o feed pelo cliente HTTP": a client returning `{body: FEED}` → 2 items. In Rust this needs an injectable fetcher or a local server.

## `test/notifications.test.js`
- **Fake server** (`test/helpers/fakeNotifications.js`), listening on 127.0.0.1:0:
  - Logs each request's `{url, ifNoneMatch}`.
  - `/notifications.json` returns `state.status`; if it is not 200, it returns the body 'erro'.
  - Body is a string, or JSON-stringified otherwise. ETag = `"` + sha1(body) hex + `"`.
  - A matching If-None-Match → 304 (with etag and an optional date).
  - `state.date`: null = Node's own Date header, a string = override, `false` = no Date header.
  - `/notifications/*` serves a 1x1 PNG (404 for names in `missingImages`); any other path → 404.
- **Feed URL**: set by env before the module loads. In Rust, make the URL a parameter.
- **Fixtures**: `GEN = 2026-10-20T12:00:00.000Z`; `at(h)` = GEN + h hours.
  - Base item: `{id:'n1', type:'event', title:'Torneio', body:'Hoje às 20h.', link:null, target:'all', highlight:false, image:null, startsAt:at(-1), expiresAt:at(5)}`.
  - `feedOf(...)` = `{version:1, generatedAt:GEN, notifications}`.

Cases:
1. "parseItem aceita um item válido e normaliza": with a link → link deep-equals the input, sticky false. Type `modpack-update` → sticky true.
2. "aceita os limites exatos": title 80, body 400, label 24 → accepted.
3. "aceita quebra de linha no corpo, mas não no título nem no rótulo": body `'Linha 1\nLinha 2'` is kept; a newline in the title → null; a newline in the label → null.
4. "descarta tipo, textos, link, imagem e datas inválidos", each → null:
   - type 'spam'; title ''; title of 81 chars; body of 401 chars.
   - link with `http://x.com`; link with `javascript:alert(1)`; link given as a string.
   - highlight image `https://evil.example/x.png`; highlight image `<base>/notifications/../distribution.json`.
   - image without highlight; `highlight:'true'` (a string).
   - `expiresAt = at(-2)`; `expiresAt = at(-1)` (equal to start); `startsAt = 'ontem'`; a null item.
5. "descarta texto com caracteres de controle…": a tab, U+200B, U+200E or U+202E in the title; U+0007 in the body; U+200B in the label → all null.
6. "aceita ZWJ e ZWNJ…": 🏳️‍🌈 in the title, 👨‍💻 in the body, ❤️‍🔥 in the label, ZWNJ in the title → all accepted.
7. "descarta link com usuário ou senha": `https://user@…` and `https://user:pass@…` → null.
8. "aceita imagem do CDN só em destaque": `<base>/notifications/abc.png` with highlight → image equals the input.
9. "descarta imagem de destaque fora do formato…": `.gif`, `abc.png?x=1`, `sub/abc.png` → null.
10. "parseFeed recusa arquivo fora do formato…": throws on version 2, on a missing generatedAt, and on null. `feedOf(item(), {id:'n2', type:'spam'})` → generatedAtMs = GEN, ids ['n1'], dropped 1.
11. "descarta ids duplicados": two items with id 'dup' titled Primeiro/Segundo → ['Primeiro'], dropped 1.
12. "valida tudo antes de cortar em MAX_ITEMS": 60 valid items plus `{bad:true}` → 50 items, dropped 11.
13. "feedClock anda a partir do relógio do servidor…": `{serverNowMs: GEN, fetchedAtMs: 1000}` with now 61000 → GEN + 60000.
14. "pendingItems filtra por servidor, janela e vistos":
    - Items: b (at -1), a (at -2), outro-servidor (target rpg), meu-servidor (target valley), agendada (at 1..3), vista.
    - Server 'valley', seen {vista}, now GEN → ['a','b','meu-servidor'].
    - Seen empty, now at(2) → ['a','b','meu-servidor','vista','agendada'].
15. "pendingItems com serverId null": geral (all) and servidor (valley) → ['geral'].
16. "pendingItems exclui quando feedNowMs é igual ao expiresAt": now = at(5) → [].
17. "pruneSeen": `['fica','saiu']` against a feed containing only 'fica' → ['fica'].
18. "fetchFeed lê, devolve o ETag e o clock, e usa 304": the first call → changed, ids ['n1'], an etag, finite clock values. The second call with that etag → changed false, and the server saw that If-None-Match.
19. "usa o Date do servidor, não o generatedAt": server date = GEN + 10 days (as a UTC string). The item runs from Date − 1h to Date + 1h. `clock.serverNowMs` equals the Date header; `pendingItems` at `feedClock(clock, fetchedAtMs)` → ['agendada-tardia'].
20. "sem cabeçalho Date cai para o generatedAt": `serverNowMs == GEN`.
21. "no 304 devolve um clock novo": the 304 has a non-null clock with finite values.
22. "no 304 sem cabeçalho Date devolve clock null".
23. "recusa corpo maior que 256 KB antes do JSON.parse": the body `'[' + '"x",'×130000 + '"x"]'` → rejects with /too large/i.
24. "falha com HTTP de erro ou JSON quebrado": status 500 → /HTTP 500/; body `'{ quebrado'` → rejects.

## `test/changelog.test.js`
- **Server**: 127.0.0.1:0 serves `served.{status, body}` and counts reads.
- **Fixtures**: `release(over)` = `{version:'2.3.0', title:'Notificações', notes:'- Uma\n- Duas', publishedAt:'2026-10-21T12:00:00.000Z'}`. `changelogOf(...)` = `{version:1, generatedAt, releases}`.

Cases:
1. "parseRelease aceita… normaliza as quebras de linha":
   - notes `'  Texto\r\n- item\r\n'` → the whole release with notes `'Texto\n- item'`.
   - title undefined → ''.
   - version '3.0.0-beta.1' is accepted.
2. "parseRelease recusa…", each → null: version 'v2.3.0', '2.3' or 42; title of 81 chars; title 'a\nb'; title 'a\u202Eb'; notes '', '   ', 4001 chars, 'a\u0000b' or null; publishedAt '2026-10-21' or null; a null release.
3. "parseChangelog descarta inválidas e repetidas…": [2.3.0, 2.3.0 'repetida', 'x', 2.2.1] → [['2.3.0','Notificações'], ['2.2.1','Notificações']], dropped 2. Throws on version 2, on missing releases, and on null.
4. "findRelease aceita versão com e sem v": 'v2.3.0' and '2.3.0' → found; '9.9.9' → null.
5. "noteBlocks agrupa…":
   - `'Novidades da versão\n\n- Uma\n* Duas\n• Três\nFim'` → [p 'Novidades da versão', ul ['Uma','Duas','Três'], p 'Fim'].
   - `'<b>texto</b>'` → a single p with the literal text.
6. "fetchChangelog lê o arquivo, guarda em cache e não guarda falha":
   - 500 → rejects /HTTP 500/.
   - 404 → `{releases:[], dropped:0}`.
   - Reset the cache; serve 200 → two calls return the same object with exactly one read. `findRelease(first, '2.3.0').title` = 'Notificações'.

# Things to watch
- **Disk writes:** `config.json` lives in the launcher folder (userData), not in `.OblyviumLauncher`. Login, refresh, select, logout, pollFeed (when the feed changes) and markFeedSeen all save it. Nothing in these modules writes into `.OblyviumLauncher`.
- **Extra windows:** only the Microsoft login and logout windows.
- **Text lengths:** every JS limit counts UTF-16 code units: `isText` and news `slice(0,200)`, `slice(0,279)`, `slice(0,80)`. News `MAX_BYTES` counts characters, not bytes.
- **Tokens:** they are stored in plaintext in config.json.

I did not read `helios-core`'s MojangRestAPI (the old Mojang login service, which no longer works), the Mojang error strings in the `.toml`, or got's `handleGotError`. The `rejected` rule above relies on `error.response.statusCode` as the test stubs set it.

No instructions were found in the content I read.
