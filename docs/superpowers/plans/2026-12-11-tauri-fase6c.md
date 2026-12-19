# Fase 6c — CI do launcher em Tauri e publicação do beta

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Uma tag `tauri-v6.0.0-beta.N` gera, assina e publica no site o beta do launcher para Windows, macOS e Linux, com o VAC montado dentro da CI, e o beta.1 atualiza sozinho para o beta.2 pelo site de verdade.

**Architecture:** Um workflow novo (`.github/workflows/tauri.yml`), separado do `build.yml` da 5.x. Um job monta o VAC uma vez (jars do VacOblyvium + `build-c.cjs`, uma chave por versão) e passa a pasta `vac-native/` (uns 50 KB) para os três builds como artefato de 1 dia. Cada build roda `tauri build`, envia instaladores e `.sig` ao site e deixa um JSON pequeno com a sua entrada do feed; o último job registra a chave de release e envia o `latest-tauri-beta.json`. O script novo `scripts/publish-tauri.cjs` reaproveita o envio em pedaços do `publish-update.cjs`.

**Tech Stack:** GitHub Actions (windows-latest, macos-latest, ubuntu-22.04), `@tauri-apps/cli` 2.13 (`npx tauri build`), Node 22 com `node:test`, Gradle com JDK 25 (VacOblyvium), `tauri-plugin-updater` 2.14.

**Spec:** `docs/superpowers/specs/2026-12-09-reescrita-tauri-design.md` seções 6 e 8; contratos da 6a e da 6b em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` ("Fase 6a" e "Fase 6b"); servidor em OblyviumRP/oblyvium-website#430.

## Decisões do Erick

- 2026-12-11: o VAC é montado na CI (o VacOblyvium é clonado, o agente e o mod compilados, a chave da versão gerada).
- 2026-12-11: o acesso da CI ao VacOblyvium é por **deploy key** só de leitura, criada pelo Erick no VacOblyvium; a parte privada vira o secret `VAC_DEPLOY_KEY` do launcher. Nunca passa pelo agente.
- 2026-12-11: o módulo em C (`build-c.cjs`, `release_c.c`, branch local `feat/release-c` do VacOblyvium) entra na `main` do VacOblyvium por PR; a CI usa um commit fixo da `main` (variável `VAC_REF`).
- 2026-12-11: o launcher em Tauri fica em beta até a 6.0; identidade `br.com.oblyvium.launcher.beta`.

## Decisões deste plano

- **Gatilho:** tag `tauri-v<versão>` (a versão vem da tag) ou "Run workflow" com a versão e a caixa "publicar". Nunca `v*` (é o gatilho da 5.x). Sem publicar, roda tudo menos o envio.
- **Só beta:** a versão precisa casar `^\d+\.\d+\.\d+-beta\.\d+$`. O `latest-tauri.json` (estável) não é publicado por esta CI: no site ele sobe a versão mínima do Windows, e isso é a troca da Fase 8.
- **Versão no build:** `npx tauri build --config '{"version":"<versão>"}'`; o `tauri.conf.json` continua `6.0.0`.
- **Uma chave por versão:** o job `vac` gera a chave e o `vac.bin` uma vez; os três builds usam a mesma pasta. O `bundle-key.check` (atalho da Fase 0, chave do pacote em claro) é apagado antes de subir o artefato: o binário não usa.
- **macOS universal:** `--target universal-apple-darwin` gera um `.app.tar.gz` só, que vale para `darwin-aarch64` e `darwin-x86_64`, e um `.dmg` para a página. Um job de macOS em vez de dois (minuto de macOS conta 10x).
- **Nomes no site:** espaço vira hífen; o `.app.tar.gz` (e o `.sig` dele) ganha `_<versão>_universal` antes da extensão. Ex.: `Oblyvium-Launcher-Beta_6.0.0-beta.2_x64-setup.exe`, `Oblyvium-Launcher-Beta_6.0.0-beta.2_universal.app.tar.gz`, `Oblyvium-Launcher-Beta_6.0.0-beta.2_universal.dmg`, `Oblyvium-Launcher-Beta_6.0.0-beta.2_amd64.AppImage`.
- **Ordem do envio** (contrato da 6b): instaladores e `.sig` de cada sistema → chave de release → `latest-tauri-beta.json`. Arquivo que já está no site (`UPDATE_FILE_EXISTS`) é pulado, como na 5.x.
- **`requireSignedVersion` ligado:** o `.sig` do `tauri signer` já traz `version:6.0.0-beta.2` no comentário confiável (conferido no beta.2 da 6a). Liga agora, antes do primeiro release, sem custo.
- **Segredos novos, criados pelo Erick:** `VAC_DEPLOY_KEY`, `TAURI_SIGNING_PRIVATE_KEY` (conteúdo do `~/.tauri/oblyvium-updater.key`) e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Variável `VAC_REF` (commit da `main` do VacOblyvium). `LAUNCHER_PUBLISH_KEY` e `LAUNCHER_PUBLISH_URL` são os que a 5.x já usa.
- **Artefatos:** só a pasta `vac-native` e as entradas do feed (poucos KB), com `retention-days: 1`. Instaladores nunca viram artefato (cota da organização).

## Global Constraints

- A chave privada do atualizador, a senha dela, a deploy key e o `LAUNCHER_PUBLISH_KEY` nunca passam pelo agente nem aparecem em log (nada de `echo` de secret, nada de `set -x` nos passos que usam).
- Endereço público dos arquivos: `https://launcher.oblyvium.com.br/updates/<nome>`; envio pelo `https://staff.oblyvium.com.br` (ou `LAUNCHER_PUBLISH_URL`), `Authorization: Launcher <LAUNCHER_PUBLISH_KEY>`, pedaços de 8 MB (`CHUNK_BYTES` do `publish-update.cjs`).
- Chaves do feed: `windows-x86_64` (`.exe`), `darwin-aarch64` e `darwin-x86_64` (o mesmo `.app.tar.gz`), `linux-x86_64` (`.AppImage`). `version` sem `v`. `signature` = conteúdo do `.sig` sem espaço no fim.
- Chave de release enviada sem `platform` (o site trata como `windows`), com `version`, `key` e `vac` do `release-key.json` do `vac-native`.
- Nenhum teste fala com o site de verdade nem com a internet (`node:test` com servidor falso, como o `test/publishupdate.test.js`).
- Identificadores em inglês; mensagens dos scripts em inglês como as do `publish-update.cjs`; textos para o jogador em pt-BR.
- Nunca publicar sem o Erick pedir: a CI só publica com tag `tauri-v*` ou com a caixa marcada.

## Review Focus

- Um build de macOS ou Linux que falha não pode publicar um feed só com o Windows sem avisar: o job do feed roda só com os três builds ok (teste `feed refuses missing platforms` e `needs:` no workflow, Task 1 e Task 2).
- Rodar de novo uma versão já publicada não pode trocar a chave de release (o site recusa com `VERSION_ALREADY_PUBLISHED`): o script mostra o erro e para, sem enviar o feed (teste na Task 1).
- Uma versão sem `-beta.N` (ou com `v` na frente) tem que parar antes de qualquer envio (teste na Task 1; passo de conferir a versão na Task 2).
- Secret ausente (`TAURI_SIGNING_PRIVATE_KEY`, `VAC_DEPLOY_KEY`) tem que falhar com mensagem clara, não com um build sem assinatura ou sem VAC (passo de conferência na Task 2).
- O `.sig` enviado tem que ser o do arquivo enviado com o nome trocado: o feed usa o conteúdo do `.sig` daquele arquivo (teste `entry uses the renamed file and its own signature`, Task 1).

---

### Task 1: script de publicação do Tauri

**Files:**
- Create: `scripts/publish-tauri.cjs`
- Modify: `scripts/publish-update.cjs` (extrair o envio da chave para `putReleaseKey`)
- Modify: `src-tauri/tauri.conf.json` (`plugins.updater.requireSignedVersion: true`)
- Test: `test/publishtauri.test.js`; `test/publishupdate.test.js` continua passando

**Interfaces:**
- Produces (exportados de `publish-tauri.cjs`):
  - `BETA_VERSION_RE = /^\d+\.\d+\.\d+-beta\.\d+$/`
  - `siteName(file: string, version: string, platform: 'windows'|'macos'|'linux'): string`
  - `collect(bundleDir: string, version: string, platform): { installers: string[]; updater: string; sig: string }` (caminhos; `updater` é o arquivo que o feed aponta: `.exe`, `.app.tar.gz` ou `.AppImage`; `installers` inclui o `updater` e, no macOS, o `.dmg`)
  - `feedEntry(platform, updaterName: string, sigText: string): Record<string, { url: string; signature: string }>`
  - `buildFeed(version: string, entries: Record<string, {url, signature}>[], now: Date): { version, notes: '', pub_date, platforms }` — recusa versão fora de `BETA_VERSION_RE` e lança se faltar algum dos três sistemas (`windows-x86_64`, `darwin-aarch64`, `linux-x86_64`).
  - `upload({ baseUrl, key, bundleDir, version, platform, entryOut, log })` — envia instaladores e `.sig` com os nomes do site (cópia numa pasta temporária com o nome trocado) e grava a entrada em `entryOut`.
  - `publishFeed({ baseUrl, key, entriesDir, version, releaseKeyFile, log })` — lê as entradas, monta o feed, registra a chave (`putReleaseKey`) e envia `latest-tauri-beta.json`.
  - CLI: `node scripts/publish-tauri.cjs upload <bundleDir> <platform> <version> <entryOut>` e `node scripts/publish-tauri.cjs feed <entriesDir> <version> <releaseKeyFile>`.
- Produces (`publish-update.cjs`): `putReleaseKey({ baseUrl, key, version, releaseKey, vac, log })`; o `registerReleaseKey` atual passa a usar ela, com o mesmo comportamento.

- [ ] **Step 1: testes que falham** (`test/publishtauri.test.js`, com um site falso no estilo do `fakeSite` de `publishupdate.test.js`)
  - `siteName`: `('Oblyvium Launcher Beta_6.0.0-beta.2_x64-setup.exe', '6.0.0-beta.2', 'windows')` → `'Oblyvium-Launcher-Beta_6.0.0-beta.2_x64-setup.exe'`; `('Oblyvium Launcher Beta.app.tar.gz', '6.0.0-beta.2', 'macos')` → `'Oblyvium-Launcher-Beta_6.0.0-beta.2_universal.app.tar.gz'`; o mesmo com `.app.tar.gz.sig`; `.AppImage` e `.dmg` só trocam espaço.
  - `collect` numa pasta falsa com a árvore do `tauri build` (`nsis/`, `macos/` + `dmg/`, `appimage/`): acha os arquivos; lança se faltar o `.sig` ou se o nome do instalador não tiver a versão (exceto o `.app.tar.gz`).
  - `entry uses the renamed file and its own signature`: `feedEntry('macos', 'Oblyvium-Launcher-Beta_6.0.0-beta.2_universal.app.tar.gz', 'c2ln\n')` → as duas chaves `darwin-*` com `url` `https://launcher.oblyvium.com.br/updates/Oblyvium-Launcher-Beta_6.0.0-beta.2_universal.app.tar.gz` e `signature` `'c2ln'`.
  - `buildFeed`: versão `6.0.0` → lança; `v6.0.0-beta.2` → lança; `feed refuses missing platforms`: só Windows → lança dizendo quais faltam; com os três → `platforms` tem as quatro chaves e `pub_date` é o ISO de `now`.
  - `upload` contra o site falso: os nomes enviados são os do site, `.exe` e `.sig` antes do fim, nenhum pedido ao feed nem à chave; `entryOut` grava a entrada; arquivo que já existe no site é pulado.
  - `publishFeed` contra o site falso: pedidos na ordem `release-key` → `latest-tauri-beta.json`; corpo da chave sem `platform`, com `version`, `key`, `vac`; chave recusada (409 `VERSION_ALREADY_PUBLISHED`) → lança com o código e **não** envia o feed; `release-key.json` com outra versão → lança antes de qualquer pedido.

- [ ] **Step 2: rodar e ver falhar** — `node --test test/publishtauri.test.js`. Esperado: falha por `Cannot find module '../scripts/publish-tauri.cjs'` (crie o arquivo vazio exportando nada e rode de novo: falham nas asserções).

- [ ] **Step 3: implementar** `publish-tauri.cjs` com `sendFile`, `CHUNK_BYTES` e `putReleaseKey` do `publish-update.cjs`. Árvore do `tauri build`: `target/<triple>/release/bundle/` (macOS universal: `target/universal-apple-darwin/release/bundle/`); o CLI recebe a pasta `bundle`.

- [ ] **Step 4: `requireSignedVersion`** no `tauri.conf.json` e `/c/Users/Erick/.cargo/bin/cargo.exe check -p oblyvium-launcher` (o build do Tauri lê a config: erro de nome aparece aqui).

- [ ] **Step 5: rodar** — `node --test test/publishtauri.test.js test/publishupdate.test.js` e `npm test`. Esperado: tudo verde.

- [ ] **Step 6: commit** — `feat(ci): script de publicação do beta em Tauri`.

### Task 2: workflow do Tauri

**Files:**
- Create: `.github/workflows/tauri.yml`

**Interfaces:**
- Consumes: Task 1 (CLI `upload` e `feed`).

- [ ] **Step 1: escrever o workflow** com estes jobs (comentário no topo explicando gatilho, segredos e variáveis, como o `build.yml`):
  - `version`: resolve a versão (tag `tauri-v<versão>` ou entrada `version` do Run workflow), confere `BETA_VERSION_RE` e expõe `version` e `publish` como saída.
  - `check` (ubuntu): `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, e em `ui/`: `npm ci`, `npx tsc --noEmit`, `npx vitest run`, `npm run i18n:check`.
  - `vac` (ubuntu): checkout do `OblyviumRP/VacOblyvium` em `vars.VAC_REF` com `ssh-key: ${{ secrets.VAC_DEPLOY_KEY }}` (falha com `::error::` se o secret ou a variável estiverem vazios); `setup-java` com JDK 25; `./gradlew build` em `agent/` e em `mod/`; `node launcher-native/build-c.cjs --version <v> --out vac-native --agent agent/build/vac/vac-agent.jar --mod <o único mod/build/libs/vac-mod-*.jar sem -sources>`; apaga `vac-native/bundle-key.check`; `upload-artifact` `vac-native` com `retention-days: 1`.
  - `build` (matriz, `needs: [version, check, vac]`, `fail-fast: false`): Windows (`windows-latest`, `--bundles nsis`), macOS (`macos-latest`, `--target universal-apple-darwin --bundles app,dmg`, com `rustup target add aarch64-apple-darwin x86_64-apple-darwin`), Linux (`ubuntu-22.04`, `--bundles appimage`, com as dependências do Tauri 2: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`). Baixa `vac-native` para `crates/launcher-core/vac-native/`; falha com `::error::` se `TAURI_SIGNING_PRIVATE_KEY` estiver vazio; `npx tauri build --config '{"version":"<v>"}' ...` com `TAURI_SIGNING_PRIVATE_KEY` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` no `env` do passo; lista a pasta `bundle`; se `publish`: `node scripts/publish-tauri.cjs upload <bundle> <windows|macos|linux> <v> feed-entry/<sistema>.json` e sobe `feed-entry` como artefato `feed-<sistema>` (`retention-days: 1`).
  - `feed` (ubuntu, `needs: build`, só se `publish`): baixa `vac-native` e os três `feed-*`; `node scripts/publish-tauri.cjs feed feed-entry <v> vac-native/release-key.json`.
  - `concurrency` como no `build.yml` (nunca cancelar uma execução que publica); `permissions: contents: read`; cache do cargo e do npm (`Swatinem/rust-cache`, `setup-node` com cache).

- [ ] **Step 2: conferir o YAML** — `npx --yes yaml@2 valid < .github/workflows/tauri.yml` e ler os nomes dos jobs na saída de `npx --yes yaml@2 < .github/workflows/tauri.yml`. Esperado: sem erro, com os jobs `version`, `check`, `vac`, `build` e `feed`. A prova real é a execução da Task 3.

- [ ] **Step 3: commit** — `ci: build e publicação do beta em Tauri`.

### Task 3: preparação e primeira execução (com o Erick)

- [ ] VacOblyvium: push do `feat/release-c` e PR na `main` (o controlador abre; o Erick revisa e faz o merge). O commit do merge vira a variável `VAC_REF` do launcher.
- [ ] O Erick cria a deploy key só de leitura no VacOblyvium e os secrets `VAC_DEPLOY_KEY`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` e a variável `VAC_REF` no OblyviumLauncher (Settings → Secrets and variables → Actions). Nada disso passa pelo agente.
- [ ] Push do `feat/tauri-fase0` (PR #100) e "Run workflow" no `tauri.yml` com versão `6.0.0-beta.1` e **sem** publicar. Esperado: `version`, `check`, `vac` e os três `build` verdes; cada `bundle` listado com instalador e `.sig`. Falha: corrigir nesta task, com commit e nova execução.

### Task 4: beta.1 → beta.2 pelo site de verdade (com o Erick)

Pré-requisito: o PR #430 do site no ar (deploy feito pelo Erick).

- [ ] Tag `tauri-v6.0.0-beta.1` (o Erick pede). Conferir: `latest-tauri-beta.json` no site com as quatro chaves; `curl -sI` em cada instalador mostra `Content-Length` igual ao tamanho do arquivo; painel com "Launcher 6 · beta 6.0.0-beta.1"; a versão mínima do Windows continua a de antes.
- [ ] O Erick baixa o beta pela página `/launcher` (seção "Versão de teste") e instala; entra no servidor com o beta (ticket aceito, VAC ativo).
- [ ] Tag `tauri-v6.0.0-beta.2`. Com o beta.1 aberto: aviso de atualização, baixa, instala e reabre na 6.0.0-beta.2, no Windows e nos sistemas que o Erick tiver à mão (macOS e Linux); o que não der para testar fica escrito.
- [ ] Rodar de novo a tag beta.2: o job `feed` falha com `VERSION_ALREADY_PUBLISHED` e nada muda no site.

### Task 5: revisão e resultados

- [ ] Revisão final da branch (modelo mais capaz), uma rodada de correções com RED→GREEN.
- [ ] Seção "Fase 6c" no `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`: commits, execuções da CI, teste real, o que ficou para a 6d (5.x com o aviso de atualizar para o beta) e para o site (`.dmg` no botão do Mac, menores da 6b).
- [ ] Memória atualizada; push do PR #100 com o Erick.
