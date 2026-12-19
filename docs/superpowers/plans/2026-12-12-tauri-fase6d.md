# Fase 6d — a 5.x convida para o beta 6.0 — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Com "Receber versões de teste" ligada, a 5.x mostra em Sobre e atualizações um convite para o launcher 6.0 beta, baixa o instalador do feed do Tauri, confere a assinatura e abre o instalador, fechando a 5.x (que continua instalada).

**Architecture:** Um módulo novo do processo principal (`app/assets/js/tauribeta.js`) lê `latest-tauri-beta.json`, escolhe a entrada do sistema, baixa com `got` e confere a assinatura minisign (BLAKE2b-512 pelo `blakejs`, Ed25519 pelo `node:crypto`) com a mesma chave pública do `tauri.conf.json`. O `index.js` expõe duas ações por IPC; a tela (`settings.tsx`, quadro do `About`) pergunta e mostra o convite pelo backend Electron.

**Tech Stack:** Electron 39 (Node 24, BoringSSL), `got` 11 (já dependência), `blakejs` (nova, versão exata), React + Zustand na `ui/`, `node --test`.

**Spec:** decisões em `docs/superpowers/plans/2026-12-11-tauri-fase6b.md` (linhas 16 e 26: dois caminhos, a 5.x confere minisign em Node com a chave do `tauri.conf.json`) e as escolhas do Erick em 2026-12-12: convite no quadro de Atualizações só com a chave ligada; Windows e Linux; Mac com link para o site; abre o beta e fecha a 5.x; a 5.x **não** é removida (fica para a Fase 7, porque o beta ainda não lê mundos, contas e config da 5.x).

## Global Constraints

- Repositório do launcher, branch nova `feat/5x-convite-beta` a partir da `origin/main` (e78c2b8, 5.4.2), num worktree próprio `E:\Oblyvium-Projects\OblyviumLauncher-6d`. Nada na `feat/tauri-fase0`.
- Versão `5.4.3` no `package.json` (e no `package-lock.json`).
- Feed: `https://launcher.oblyvium.com.br/updates/latest-tauri-beta.json`. Formato: `{ "version": "6.0.0-beta.N", "pub_date": "...", "platforms": { "<chave>": { "url": "...", "signature": "<base64>" } } }`.
- Chaves de plataforma: Windows x64 → `windows-x86_64`; Linux x64 → `linux-x86_64`. Mac e outras arquiteturas: sem instalação, só o link `https://oblyvium.com.br/launcher`.
- Só aceitar `url` `https:` no host `launcher.oblyvium.com.br`, sem usuário/senha; `version` casando `^\d+\.\d+\.\d+-beta\.\d+$`.
- Chave pública (texto exato do `src-tauri/tauri.conf.json` da `feat/tauri-fase0`): `dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ5RTNBOTZGRjQ5ODgzRDAKUldUUWc1ajBiNm5qU2VjMXVhQ3BVNUNrcTk4OU51dzhFMk9iQmE0K2JkREJuVUVVRXlCOStsSzEK`
- Assinatura: só o algoritmo minisign pré-hash `ED` (recusar `Ed` legado); `key_id` igual ao da chave; Ed25519 sobre `blake2b512(arquivo)`; assinatura global sobre `assinatura(64 bytes) ‖ comentário confiável`; o comentário confiável precisa ter o campo `version:<versão do feed>` (separado por tab), como o `verify_signed_version` do tauri-plugin-updater 2.14.1.
- O Electron da 5.x **não tem** `createHash('blake2b512')` ("Digest method not supported", testado no 5.4.2 instalado); Ed25519 funciona. Por isso o `blakejs`.
- Arquivo baixado: Windows em `app.getPath('temp')`; Linux em `~/Applications/Oblyvium-Launcher-Beta.AppImage` com modo 755. Baixar para `<destino>.part`, conferir, só então renomear. Limite de 300 MB.
- Identificadores em inglês; texto do jogador em pt-BR. Testes nunca falam com a internet (servidor HTTP local vale).
- Push, PR, tag `v5.4.3` e publicação só com o sim do Erick.

## Review Focus

1. Feed fora do ar ou JSON quebrado → o quadro não mostra convite nem erro assustador; a chave e o "Verificar agora" seguem como hoje. (Task 2, teste `checkInvite_returns_null_when_the_feed_fails`.)
2. Download interrompido ou assinatura errada → nada é executado e o `.part` some; o jogador vê "O instalador do beta não passou na conferência. Tente de novo mais tarde." (Task 2, teste `downloadVerified_removes_the_part_on_a_bad_signature`.)
3. Chave desligada depois de ver o convite → o convite some na hora. (Task 3, na própria tela: o convite depende de `settings.allowPrerelease`.)
4. Clique duplo em "Instalar o beta" → um download só. (Task 3: botão desabilitado enquanto `state` é `downloading`.)
5. AppImage já existente de um beta anterior → é substituído pelo novo, sem erro. (Task 2, teste `downloadVerified_replaces_an_existing_file`.)

---

### Task 1: Conferência minisign

**Files:**
- Create: `app/assets/js/tauribeta.js`
- Create: `test/tauribeta.test.js`
- Modify: `package.json`, `package-lock.json` (dependência `blakejs` com versão exata)

**Interfaces:**
- Produces: `verifyMinisign(data: Buffer, signatureB64: string, publicKeyB64: string, version: string): void` (lança `Error` com mensagem em inglês para o log); `PUBLIC_KEY: string`.

- [ ] **Step 1: Testes que falham.** No teste, gerar um par Ed25519 com `crypto.generateKeyPairSync('ed25519')`, montar a chave pública minisign (`"Ed"` + key_id de 8 bytes + 32 bytes crus, em base64, dentro do texto `untrusted comment: ...\n<base64>\n`, tudo em base64 como o tauri) e um helper `signMinisign(data, privateKey, keyId, trustedComment, alg = 'ED')` que gera o arquivo de assinatura minisign em base64. Casos:
  - `valid_signature_passes` com comentário `timestamp:1\tfile:x\tversion:6.0.0-beta.6`.
  - `tampered_file_fails`, `other_key_id_fails`, `legacy_Ed_algorithm_fails`.
  - `tampered_trusted_comment_fails` (trocar o comentário depois de assinar).
  - `version_mismatch_fails` (feed diz `6.0.0-beta.7`) e `missing_version_fails`.
  - `blake2b512_matches_rfc7693`: `blakejs.blake2b(Buffer.from('abc'), null, 64)` em hex começa com `ba80a53f981c4d0d6a2797b69f12f6e9`.
  - `public_key_constant_parses`: `PUBLIC_KEY` decodifica para um key_id `49E3A96FF49883D0` (lido do comentário e conferido contra os 8 bytes).
- [ ] **Step 2:** `node --test test/tauribeta.test.js` → FAIL (módulo não existe).
- [ ] **Step 3:** `npm install --save-exact blakejs`; implementar `verifyMinisign` e `PUBLIC_KEY` em `tauribeta.js`. Chave Ed25519 crua vira `KeyObject` por SPKI DER (prefixo hex `302a300506032b6570032100` + 32 bytes) e `crypto.verify(null, msg, key, sig)`.
- [ ] **Step 4:** `node --test test/tauribeta.test.js` → PASS. Rodar o mesmo arquivo dentro do Electron do 5.4.2 instalado (`ELECTRON_RUN_AS_NODE=1 "<Programs>\Oblyvium Launcher\Oblyvium Launcher.exe" --test test/tauribeta.test.js` ou um script que chama `verifyMinisign` com os dados do teste) → passa.
- [ ] **Step 5:** commit `feat(beta): confere a assinatura minisign do launcher 6.0 em Node`.

### Task 2: Feed, escolha da plataforma e download conferido

**Files:**
- Modify: `app/assets/js/tauribeta.js`, `test/tauribeta.test.js`

**Interfaces:**
- Consumes: `verifyMinisign`, `PUBLIC_KEY` (Task 1).
- Produces:
  - `platformKey(platform: string, arch: string): 'windows-x86_64' | 'linux-x86_64' | null`
  - `pickEntry(feed: unknown, key: string): { version: string, url: string, signature: string } | null`
  - `checkInvite({ fetchJson? }): Promise<{ kind: 'install', version: string } | { kind: 'site', version: string } | null>` — `site` quando `platformKey` é `null` mas o feed tem versão.
  - `downloadVerified(entry, dest: string, onProgress: (percent: number) => void): Promise<string>` — devolve `dest`.
  - `FEED_URL`, `SITE_URL = 'https://oblyvium.com.br/launcher'`.

- [ ] **Step 1: Testes que falham:**
  - `platformKey`: `('win32','x64')→'windows-x86_64'`, `('linux','x64')→'linux-x86_64'`, `('darwin','arm64')→null`, `('win32','arm64')→null`.
  - `pickEntry` recusa (→ `null`): `http://launcher.oblyvium.com.br/...`, outro host, `https://u@launcher.oblyvium.com.br/...`, versão `6.0.0`, plataforma ausente, feed `null`.
  - `checkInvite_returns_null_when_the_feed_fails` (`fetchJson` que lança) e `checkInvite_gives_site_on_mac` (simular `process.platform` por parâmetro `platform`/`arch` opcional).
  - Com servidor HTTP local (`http.createServer` em `127.0.0.1`, e `downloadVerified` aceitando um `allowHost` só nos testes): `downloadVerified_writes_the_verified_file`, `downloadVerified_removes_the_part_on_a_bad_signature` (lança `Error` cuja mensagem pt-BR é "O instalador do beta não passou na conferência. Tente de novo mais tarde." e não deixa `dest` nem `dest.part`), `downloadVerified_replaces_an_existing_file`, `downloadVerified_refuses_more_than_300_MB` (servidor manda `Content-Length` acima do limite).
- [ ] **Step 2:** `node --test test/tauribeta.test.js` → FAIL.
- [ ] **Step 3:** implementar com `got.stream` (timeout de 30 s sem dados), progresso por `downloadProgress`, `fs.rename` do `.part` só depois de `verifyMinisign` sobre o arquivo lido inteiro (300 MB cabe na memória do processo principal; `shortcut:` lê o arquivo inteiro para conferir, trocar por stream se o instalador passar de 300 MB).
- [ ] **Step 4:** `node --test test/tauribeta.test.js` → PASS; `npm test` → tudo passa.
- [ ] **Step 5:** commit `feat(beta): lê o feed do 6.0 e baixa o instalador conferido`.

### Task 3: IPC, backend e convite na tela

**Files:**
- Modify: `index.js` (IPC), `app/assets/js/tauribeta.js` (`launch`), `ui/src/backend/types.ts`, `ui/src/backend/electron.ts`, `ui/src/backend/mock.ts`, `ui/src/pages/settings.tsx` (função `About`), `ui/src/i18n/*` (se o `i18n:check` exigir as chaves novas)
- Test: `test/tauribeta.test.js` (só `launchArgs`)

**Interfaces:**
- Consumes: `checkInvite`, `downloadVerified`, `SITE_URL` (Task 2).
- Produces:
  - `tauribeta.launchArgs(file: string, platform: string): { command: string, args: string[] }` — Windows: o próprio `.exe`, sem argumentos (instalador normal, que oferece abrir o beta no fim); Linux: o AppImage depois de `chmod 755`.
  - IPC no `index.js`: `ipcMain.handle('tauriBeta:check', () => checkInvite())`; `ipcMain.handle('tauriBeta:install', (e) => ...)` baixa (progresso por `e.sender.send('tauriBeta:progress', percent)`), roda `launchArgs` com `spawn(..., { detached: true, stdio: 'ignore' }).unref()` e depois `app.quit()`. Erro volta como `{ error: string }` em pt-BR.
  - Backend (`types.ts`): `betaInvite(): Promise<{ kind: 'install' | 'site', version: string } | null>`; `installBeta(onProgress: (percent: number) => void): Promise<void>` (rejeita com a mensagem pt-BR); no `mock.ts`, `betaInvite` devolve `null`.

- [ ] **Step 1: Teste que falha:** `launchArgs('C:\\t\\b.exe','win32')` → `{ command: 'C:\\t\\b.exe', args: [] }`; `launchArgs('/h/Applications/x.AppImage','linux')` → `{ command: '/h/Applications/x.AppImage', args: [] }`.
- [ ] **Step 2:** FAIL; **Step 3:** implementar `launchArgs`, o IPC e o backend; **Step 4:** PASS.
- [ ] **Step 5: Tela.** No `About`, abaixo do quadro de atualização, só quando `settings.allowPrerelease` está ligada e `betaInvite()` devolveu algo (pedir ao montar e quando a chave liga):
  - Título: `Launcher 6.0 beta disponível ({v})`.
  - Aviso (texto exato): `O launcher 6.0 é uma versão de teste e pode ter bugs. Ele instala separado e ainda não leva seus mundos, contas e configurações; a 5.x continua instalada para você voltar quando quiser.`
  - `kind: 'install'`: botão `Instalar o beta 6.0`; durante o download, `Baixando o beta… {p}%` e botão desabilitado; erro mostra a mensagem que voltou.
  - `kind: 'site'`: botão `Baixar no site`, abrindo `SITE_URL` no navegador pelo caminho de links externos que a 5.x já usa.
- [ ] **Step 6:** `npm test`, `npx vitest run` e `npx tsc --noEmit -p .` em `ui/`, `npm run i18n:check` se existir → tudo passa.
- [ ] **Step 7:** versão `5.4.3` no `package.json`/lock; commit `feat(beta): a 5.x convida para o launcher 6.0 beta (5.4.3)`.

### Task 4: Teste no app 5.x local (com o Erick)

- [ ] **Step 1:** `npm start` no worktree (fora do app do Claude, pelo Win+R ou terminal do Erick); ligar "Receber versões de teste"; o convite mostra a versão do feed real.
- [ ] **Step 2:** "Instalar o beta 6.0" baixa, confere e abre o instalador do beta; a 5.x fecha. Desligar a chave esconde o convite.
- [ ] **Step 3:** com o Erick: push da branch, PR para `main`, e depois a tag `v5.4.3` pelo `build.yml` da 5.x (publica para todos os jogadores da 5.x).
- [ ] **Step 4:** seção "Fase 6d" no `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` da `feat/tauri-fase0`.
