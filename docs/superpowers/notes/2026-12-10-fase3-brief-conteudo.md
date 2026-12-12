# Fase 3 — levantamento: conteúdo assinado e pacote da rede (5.4.2)

# Brief: signed content (`core/conteudo.js`) and the network pack (Electron → Rust)

Root: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`. Source of truth: `app/assets/js/core/conteudo.js` (207 lines). It calls only `crypto`, `fs-extra`, `got` 11.8.6, `path`, helios `LoggerUtil` and `@electron/remote` (for the log file). The only caller is `launchservice.js:562-563`.

**Corrections to what the plan/spec assume:**
- There is **no linking or copying** of store files into the instance and **no cleanup** of unused store files. The launcher only fills a hash-addressed store plus a list of accepted manifests. The `caminho` field of each manifest line is parsed and then **never used** by the launcher. Something on the game side reads `oblyvium/` (manifests + store + `cobre.txt`); it is not in this repo, and a search of `*.java`/`*.kt` under `E:\Oblyvium-Projects` for `cobre.txt` / `em-uso.txt` / `oblyvium-manifesto` found nothing.
- There is **no ETag / If-None-Match**. Every request sends `cache-control: no-cache`. The only "cache" is the local copy of a manifest, which is reused because its name is its SHA-256.

## Paths

- `gameDir` = the selected profile's game dir, `ProfileManager.getGameDir(serverId, profileId)` (`launchservice.js:305`). Default profile: `<data>/instances/<serverId>`; other profiles: `<data>/instances/.perfis/<profileId>/<serverId>` (see fase2 brief §Profiles). **So each profile has its own copy of the store** (no sharing between profiles).
- Content root `raiz = <gameDir>/oblyvium` (`conteudo.js:79`). For the main server that is `instances/oblyvium/oblyvium`.
  - `raiz/manifestos/<sha256>.manifesto` and `<sha256>.manifesto.sig` (90).
  - `raiz/loja/<first 2 hex>/<sha256>`: store file, no extension (`caminhoNaLoja`, 74-76).
  - `raiz/em-uso.txt`: the accepted manifest hashes (143).
- Network pack: `<gameDir>/oblyvium/conteudo/rede/` (173), holding `principal.zip` (190) and `cobre.txt` (201).
- Log: `<userData>/conteudo.log`, i.e. `%APPDATA%\Oblyvium Launcher\conteudo.log` (`registrar`, 65-72). **⚠ Append-only, never rotated.** Errors are swallowed (no Electron remote → nothing is written).

## Constants (`conteudo.js:9-19`)

- `BASE = 'https://launcher.oblyvium.com.br/conteudo/'`.
- `CHAVES`: 2 Ed25519 public keys for manifests, `conteudo.js:11-12`.
- `CHAVES_REDE`: 1 Ed25519 public key for the network pack, `conteudo.js:15`. **The manifest keys do not verify the network pack, and the network key does not verify manifests** (test 4).
- Key format: base64 of DER SPKI. The prefix `MCowBQYDK2VwAyEA` is the fixed 12-byte header `30 2a 30 05 06 03 2b 65 70 03 21 00`, and the **last 32 bytes are the raw Ed25519 key**. In Rust: base64-decode, check the 44-byte length + header, take `[12..]`.
- `HASH = /^[0-9a-f]{64}$/` (lowercase only), `SHA1 = /^[0-9a-f]{40}$/`, `SIMULTANEOS = 12`.

## 1. Signed content: `sincronizar(gameDir, h, signal)` (78-147)

**HTTP: `baixar(url, signal)` (54-63)**
- `got(url, {responseType:'buffer', timeout:{request:120000}, retry:{limit:2}, headers:{'cache-control':'no-cache'}})`.
  - `timeout.request` covers the whole request (120 s).
  - got 11 defaults apply: redirects are followed, gzip is decoded, non-2xx throws `HTTPError`.
  - Retries: up to 2 more tries, only for GET on network errors and status 408/413/429/500/502/503/504/521/522/524. Backoff is about 1 s then 2 s (+ up to 100 ms noise), and `Retry-After` is honoured.
- Abort is checked **only before and after** the request. The signal is not passed to got, so a download in flight runs to the end (up to 120 s × 3). On abort it throws `Error('cancelado')`; `launch` sees `signal.aborted` and returns `false` quietly (`launchservice.js:614`).

**Steps**
1. **Manifest list** (81-87): GET `BASE + 'em-uso.txt'`. Decode as UTF-8, split on `\n`, trim each line, keep the lines that match `HASH`. Anything else is dropped silently. **The list is not signed.**
   - On any error: warn, log `loja: lista indisponível: …`, **return `false` (no throw)**. Launch goes on with whatever is on disk, and the local `em-uso.txt` is left alone.
2. **Each manifest, in order** (89-111):
   - If both `<hash>.manifesto` and `.sig` exist locally, read them. Otherwise GET `BASE+'manifestos/'+hash+'.manifesto'` and then `…'.manifesto.sig'`. The sig is text.
   - Accept only if `sha256(bytes) === hash` **and** `assinaturaConfere(bytes, sig)` with `CHAVES` (101).
   - **Bad hash or bad signature → `logger.warn(... 'ignorado')` and `continue`.** The manifest is skipped, nothing is thrown, and the UI gets no message. The bad file is **not deleted**. ⚠ A local copy that is corrupt but complete is re-read on every launch and never downloaded again, so that manifest is skipped forever until someone deletes the file.
   - **⚠ Writes** `destino` and `destino.sig` (`fs.outputFile`, creates dirs, not atomic) **before** parsing (105-107). These writes happen even when the files came from disk.
   - Then `lerManifesto`. A parse error, a download error or a write error is caught (108-110): warn `não baixado` and skip that manifest. ⚠ A manifest that is signed but malformed is still saved to disk.
3. **Missing store files** (112-119): de-duplicate by sha256 across all accepted manifests. A file counts as missing if `loja/xx/<hash>` does not exist. **Only existence is checked; a present file is never re-hashed.** `total` = the sum of the manifest `tamanho` of the missing files.
4. If anything is missing: `h.onStatus('Baixando o conteúdo do Oblyvium')` (123).
5. **Workers** (125-142): `min(12, missing)` async workers share one queue and `pop()` from the end, so the order is the reverse of insertion. For each hash:
   - GET `BASE+'loja/'+xx+'/'+hash`.
   - If `sha256 !== hash` → **throw `'arquivo <hash> chegou diferente'`**.
   - **⚠ Write** `destino.tmp`, then `fs.move(tmp, destino, {overwrite:true})`.
   - `feito += dados.length` (real bytes, not the manifest size), then `h.onProgress({phase:'conteudo', percent: min(100, round(feito*100/total))})` when `total > 0`. If `tamanho` was `NaN`, `total` is `NaN` and no progress is sent.
   - `Promise.all`: the first error rejects. ⚠ The other workers keep running in the background, and a `.tmp` file can be left behind.
6. **⚠ Write** `raiz/em-uso.txt` = the accepted hashes joined with `\n` plus a trailing `\n` (143). With zero accepted manifests it becomes `"\n"`. Then log and return `true`.

**Manifest format `oblyvium-manifesto 1`: `lerManifesto(texto)` (37-52)**
- Lines are split on `'\n'` only. **CRLF breaks it**: line 0 must be exactly `oblyvium-manifesto 1`, otherwise it throws `'manifesto inválido'`.
- **Lines 1-3 are skipped without any check.** The test fixture uses `canal release`, `criado 1`, `nivel 1`.
- From line 4 on, empty lines are skipped. Every other line is split on a single space and must have `≥4` parts, `partes[0]==='arquivo'` and `HASH.test(partes[1])`, otherwise it throws `'linha inválida no manifesto: '+linha`.
- Each line gives `{sha256, tamanho: Number(partes[2]) (no check; can be NaN), caminho: partes.slice(3).join(' ')}`, so the path can contain spaces.
- Rust: keep `caminho` as a `String`. If the port ever uses it to place files, it **must** reject `..`, absolute paths and drive prefixes. 5.x never needs to, because it never uses `caminho`.

**Signature: `assinaturaConfere(dados, assinatura, chaves = CHAVES)` (25-35)**
- `Buffer.from(assinatura.trim(), 'base64')`. Node is **lenient**: it accepts missing padding and the url-safe alphabet, and stops at junk. Rust `base64::STANDARD` is strict. Either decode leniently (trim, then try STANDARD and fall back to `STANDARD_NO_PAD` / URL-safe) or decide that strict is acceptable. A decode failure must mean "does not verify", never an error.
- Each key is tried in turn: `crypto.verify(null, dados, spkiKey, sig)`, plain Ed25519 (no prehash, no context). Any throw counts as `false`. **One matching key is enough.**
- **What is signed: the exact raw bytes of the file.** No canonicalization, no trimming, and line endings stay as they are. For manifests, the same bytes must also hash to the name.

## 2. Network pack: `sincronizarRede(gameDir, h, signal)` (149-205)

It is a single resource pack zip ("as texturas do Oblyvium") plus a list of SHA-1 hashes it "covers". My guess is that these are server resource-pack hashes the game mod can skip; the consumer is not in this repo.

**Steps**
1. GET `BASE+'rede/atual.txt'` and `BASE+'rede/atual.txt.sig'` (177-178).
2. Check `assinaturaConfere(lista, sig, CHAVES_REDE)` over the raw bytes of `atual.txt`.
   - **Bad signature → warn and log `rede: assinatura inválida`, return `false` (no throw).** The pack on disk stays as it is.
   - A network error or a `lerRede` error is caught too and also returns `false`.
3. `principal.zip`: if it exists, the **whole file is read and SHA-256 hashed** (191).
4. If that hash ≠ `pack.sha256`:
   - `h.onStatus('Baixando as texturas do Oblyvium')`.
   - GET `BASE+'rede/'+sha256+'.zip'`, outside the try. **A network error or a hash mismatch (`'pack da rede chegou diferente'`) throws and fails the launch.**
   - **⚠ Write** `principal.zip.tmp`, then move with overwrite.
   - No progress events are sent for the pack.
5. **⚠ Write** `cobre.txt` = the `cobre` hashes joined with `\n` plus a trailing `\n` (201). This is rewritten on every successful run.
- `pack.tamanho` is parsed and never used.
- The signature only covers `atual.txt`. The zip is tied to it by its SHA-256.

**Format `oblyvium-rede 1`: `lerRede` (149-170)**
- Lines are split on `\n` and **trimmed**, so CRLF is fine here, unlike manifests. Empty lines are dropped.
- Line 0 must be `oblyvium-rede 1`.
- Every later line must be exactly one of:
  - `pack <sha256> <tamanho>` (3 parts, `HASH`). If there are several, the last one wins.
  - `cobre <sha1>` (2 parts, `SHA1`).
- Anything else throws `'linha inválida na lista do pack da rede: '+linha`. No `pack` line → `'lista do pack da rede sem pack'`.

## 3. When it runs, and what the UI sees

- It runs only in `launch()` (`launchservice.js:537`), after `ensureJava` and `prepareFiles` have finished. `prepareFiles` refreshes the distro, verifies and downloads the helios files (phases `verify`/`download`), disables mods on a version change, and disables blocked content.
- Order: `Baixador.checkSignal` → **`sincronizarRede`** → **`sincronizar`** (562-563) → status `preparingToLaunch` → auth validate → VAC ticket → spawn.
- **Not run** by `launchInstance` (the player's own instances, 629+) or by `verifyOnly` (386+). "Verify files" does not touch content.
- Status strings sent to the UI, both in pt-BR, both run through `t()` in `ui/src/backend/electron.ts:249-255`:
  - `'Baixando as texturas do Oblyvium'` (`conteudo.js:193`);
  - `'Baixando o conteúdo do Oblyvium'` (123).
  - Neither is sent when nothing needs downloading.
- Progress: `{phase:'conteudo', percent}`. `ui/src/store/launcher.ts:440-444` treats any phase other than `java` as the game-files task bar, so no UI change is needed.
- Errors: a store-file failure or a pack failure throws. `launch` wraps it as `LaunchError(q('landing.launch.failureTitle'), motivo(err))` (621-622), so the player sees the raw message, e.g. `arquivo <hash> chegou diferente`. A missing list, a bad signature or a bad manifest is never shown to the player.

## 4. Player mods / optional mods

- Content writes **only** under `<gameDir>/oblyvium/`: `manifestos/`, `loja/`, `em-uso.txt` and `conteudo/rede/{principal.zip,cobre.txt}`, plus `conteudo.log` in userData. It **never touches `mods/`, `resourcepacks/`, `config/`, `options.txt`, or anything a player installed**, and it **never deletes anything**, not even stale store files, stale manifests or leftover `.tmp` files.
- Overwrites: manifests and `.sig` (same bytes, rewritten every launch), store files (only when missing), `principal.zip` (when the hash differs), `em-uso.txt`, `cobre.txt`.
- Player mods and optional mods are handled elsewhere (`ContentManager.disableModsOnVersionChange`, `disableBlockedContent` in `prepareFiles`). Those are fase-2/other-module concerns, and content does not interact with them.
- Port rule: the Rust module must stay inside `<gameDir>/oblyvium/`. If GC is added later, it must be new behaviour behind its own decision, because 5.x has none.

## 5. Existing tests (`test/conteudo.test.js`, run with `node --test "test/*.test.js"`)

1. **`manifesto lido com caminhos e hashes`** (6-11):
   - `'oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\narquivo '+a*64+' 3 modelos/x.obm\n'` → `[{sha256:a*64, tamanho:3, caminho:'modelos/x.obm'}]`.
   - `'outra coisa'` throws.
2. **`assinatura de chave estranha não confere`** (13-18): a fresh Ed25519 key signs `'conteudo'`; `assinaturaConfere` with the default `CHAVES` → `false`.
3. **`lista do pack da rede lida…`** (20-26):
   - `'oblyvium-rede 1\npack '+b*64+' 10\ncobre '+c*40+'\ncobre '+d*40+'\n'` → `{pack:{sha256:b*64, tamanho:10}, cobre:[c*40, d*40]}`.
   - A list without `pack` throws.
   - A `oblyvium-manifesto 1` header throws.
4. **`assinatura do pack da rede só confere com a chave da rede`** (28-35): a fresh key signs `'oblyvium-rede 1'`. Verify with `[that SPKI base64]` → `true`; with the default `CHAVES` → `false`.
- **No fixture files and no committed test keys.** Keys are made at runtime with `generateKeyPairSync('ed25519')`. Rust tests can use `ring::signature::Ed25519KeyPair::generate_pkcs8` (or a fixed test seed) and build the SPKI base64 as `header ‖ pubkey` so `assinaturaConfere` runs through its real parser.
- `sincronizar` / `sincronizarRede` (HTTP, store, abort) have **no tests at all**. The `conteudo` matches in `test/modrinth.test.js`, `repairreceiver.test.js` and `helpers/fakeModrinth.js` are unrelated (the Portuguese word for content).

## 6. Rust crates

All of these are already in `Cargo.lock`:
- **Ed25519 verify:** `ring 0.17.14` (in the tree through rustls/hickory). Use `ring::signature::UnparsedPublicKey::new(&ED25519, raw32).verify(msg, sig)`. Adding it as a direct dep adds no new crate. `aws-lc-rs` is also present and has the same API. `ed25519-dalek` is **not** in the lock; do not add it.
- **SHA-256:** `sha2 0.10.9`. It is a dev-dependency today (`crates/launcher-core/Cargo.toml`), so move it to `[dependencies]`. For hex output, `format!("{:x}")` is enough; `hex 0.4.3` is also in the lock.
- **base64:** `0.22.1`, also dev-only today, so move it. See §1 on leniency.
- **HTTP:** `reqwest 0.13` + `tokio` (already used in `distro/fetch.rs`).
  - Retries are needed by hand: 2 extra tries on the got status codes listed in §1, with ~1 s/2 s backoff. Add the `no-cache` header and a 120 s total timeout.
  - Concurrency: `tokio::sync::Semaphore` or `futures-util` (in the lock), or 12 tasks on a shared `Mutex<Vec>` queue.
- **Tests:** `tempfile` and `testserver.rs` already exist (routes with status, body and headers).
- **Cancel:** better than 5.x if the cancel token also drops the request in flight. That changes nothing visible except a faster cancel.

## Proposed split / parity test

**Sub-phase 3-C, "conteúdo"**: a module `crates/launcher-core/src/conteudo/`, independent of the helios download and Java sub-phases. It only needs a `game_dir: &Path`, a base URL (injectable for tests), a status/progress callback and a cancel token.
- Pure parts, unit-tested first:
  - `ler_manifesto`, `ler_rede`, `assinatura_confere(bytes, sig_b64, keys)`, `caminho_na_loja`;
  - Rust ports of the 4 JS tests, plus the extra cases: CRLF manifest rejected, lines 1-3 ignored, path with spaces, uppercase hash rejected, multiple `pack` lines (last wins), lenient base64.
- IO parts, tested against `testserver`:
  - `sincronizar` / `sincronizar_rede`;
  - cases: list 404 → `Ok(false)` and no files written; bad manifest signature → skipped and not in `em-uso.txt`; store file with the wrong hash → `Err`; manifest already local → no GET; pack unchanged → no zip GET; bad network-pack signature → `Ok(false)` and the old `principal.zip` kept.
- Wired into the Rust `launch` after the file download and before auth, in the same order (rede first).

**Parity with 5.x (golden test)**
1. Make a test key pair. Sign two manifests (one with a path that has a space, plus a shared file) and one `atual.txt`. Make one more manifest signed by a foreign key. Serve all of it from a local HTTP server.
2. Run 5.x `sincronizarRede` and `sincronizar` against it with `BASE` and the key lists patched in a node harness (test-only copies, never committed private keys). Run the Rust port against the same server into a second temp dir.
3. Compare the two trees: the same file list, SHA-256 of every file, byte-identical `em-uso.txt` and `cobre.txt`, `.sig` files byte-identical. The foreign-key manifest must be missing from both `em-uso.txt` files and get no store files.
4. Real-data check (read-only, no keys involved): point the Rust port at the production `BASE` into a temp `gameDir`, then diff against a real 5.4.2 `instances/oblyvium/oblyvium/` tree (`em-uso.txt` equal; every `loja` file present, with name = SHA-256).
5. Flip one byte in a signature and in a store file → Rust and 5.x both reject in the same way (manifest skipped vs launch error).
