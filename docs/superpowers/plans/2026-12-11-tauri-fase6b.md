# Fase 6b — o site publica o launcher em Tauri

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O site aceita e serve os feeds do atualizador do Tauri (`latest-tauri.json` e `latest-tauri-beta.json`) com os instaladores e as assinaturas, deixa o beta entrar no servidor e oferece o beta para baixar à parte, com aviso.

**Architecture:** Tudo no repositório `oblyvium-website`. O `updates.ts` ganha o feed do Tauri ao lado dos `latest*.yml`: o mesmo envio em pedaços da CI e do painel, a mesma regra de "o arquivo apontado já precisa estar lá", agora conferindo a assinatura contra o `.sig` enviado. O `policy.ts` passa a entender versões `x.y.z-beta.N`: o ticket aceita, a chave de release registra, a versão mínima nunca anda por causa de um beta. A página `/launcher` ganha um bloco "Versão de teste" lido do feed de beta, e o painel mostra as duas versões do launcher novo.

**Tech Stack:** Next.js / TypeScript, zod, vitest, Prisma (sem migração nova), nginx do CDN (`infra/launcher-cdn/nginx.conf`).

**Spec:** `docs/superpowers/specs/2026-12-09-reescrita-tauri-design.md` seções 6 e 8; contratos da revisão final da 6a em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` ("Fase 6a"); formato do feed: o JSON estático do `tauri-plugin-updater` 2.14 (`version`, `notes`, `pub_date`, `platforms.<chave>.{url, signature}`). Código do site lido da `origin/master` em `b7612067`.

## Decisões do Erick

- 2026-12-11: o launcher em Tauri fica em beta até o lançamento da 6.0.
- 2026-12-11: dois caminhos para o beta: baixar à parte no site, ou atualizar pela 5.x com um aviso. A 5.x continua instalada; o beta tem identidade própria e os dois convivem. O caminho pela 5.x é uma versão nova da 5.x (plano 6d, a partir da `main`); este plano só garante o que o site precisa para ele.

## Decisões deste plano

- **Repositório e branch:** worktree novo do `oblyvium-website` a partir da `origin/master` (o checkout local está em outro branch com mudança não commitada; não mexer nele), branch `feat/launcher-tauri-feed`, PR no fim. Deploy só com o Erick.
- **Quem escreve o feed:** a CI envia o JSON gerado pelo Tauri; o site valida antes de aceitar, como faz com o `latest.yml`. Cada `platforms.<chave>.url` precisa ser `https://<LAUNCHER_HOST>/updates/<nome>`, com `<nome>` já em `updates/`, e o `signature` precisa ser igual ao conteúdo de `<nome>.sig`, também já em `updates/`. Feed que anuncia uma plataforma sem arquivo é recusado (contrato I-6b-2 da 6a).
- **Estável entra também no beta** (contrato I-6b-1): quando o `latest-tauri.json` entra e o beta não existe ou tem versão menor, o site grava o mesmo conteúdo em `latest-tauri-beta.json` (atômico). Quem está numa beta vê a estável.
- **Versões:** o único pré-lançamento aceito é `-beta.N` (o mesmo do APK). `6.0.0-beta.2 < 6.0.0-beta.10 < 6.0.0`. Versão mínima só estável (`1.2.3`); um beta nunca vira versão mínima nem pendente. O `latest-tauri.json` só aceita versão estável; o de beta aceita as duas. Nenhum feed aceita versão menor que a que já está nele (igual pode, para reenviar).
- **Chave de release:** o feed do Tauri usa a plataforma de release `windows`, como o `latest.yml` (a chave é por versão, uma para os três sistemas). Sem chave registrada para a versão, o feed é recusado (`RELEASE_KEY_MISSING`), como hoje.
- **Página `/launcher`:** o bloco "Versão de teste" aparece só quando o feed de beta tem versão maior que a do `latest-tauri.json` (ou não há estável do Tauri), com o botão de cada sistema que tem arquivo no feed de beta.
- **Caminho pela 5.x (6d):** a 5.x lê o `latest-tauri-beta.json`, baixa o instalador e confere a assinatura minisign em Node (`blake2b512` + Ed25519, os dois no `node:crypto`) com a mesma chave pública do `tauri.conf.json`. Por isso o site não precisa de um arquivo extra para a 5.x.
- **`Content-Length`:** o nginx do CDN serve arquivo estático com `Content-Length` (sem `gzip` ligado). A conferência é na 6c, com `curl -I` no instalador publicado de verdade.
- **`requireSignedVersion`:** fica para a 6c (é configuração do launcher e depende do comentário que o `tauri signer` grava no `.sig`).

## Global Constraints

- Identificadores, chaves e ids em inglês; texto para o jogador e para a staff em pt-BR.
- Nomes de arquivo em `updates/` sem espaço (regra atual `assertNoSpacesInUpdateFileName`); a CI da 6c troca os espaços dos nomes do Tauri por hífen antes de enviar e gera o JSON com os nomes trocados.
- Instaladores e `.sig` são imutáveis (409 `UPDATE_FILE_EXISTS` se o nome já existe); só os feeds são regravados.
- Feeds do Tauri com no máximo 64 KB (`MAX_LATEST_YML_BYTES`).
- Chaves de plataforma aceitas no feed: `windows-x86_64`, `windows-x86_64-nsis`, `darwin-aarch64`, `darwin-aarch64-app`, `darwin-x86_64`, `darwin-x86_64-app`, `linux-x86_64`, `linux-x86_64-appimage`. Arquivo de cada uma: `windows-*` → `.exe`; `darwin-*` → `.app.tar.gz`; `linux-*` → `.AppImage`.
- Nenhum teste fala com a internet; testes do site com `vitest` e pasta temporária, como os de `src/lib/launcher/__tests__/updates.test.ts`.
- Nada é publicado no site de produção neste plano.

## Review Focus

- Um beta publicado não pode mudar a versão mínima do Windows: se mudar, todo jogador da 5.4.2 leva "Atualize o launcher para jogar" (teste `feed beta não mexe na versão mínima`, Task 1).
- Uma versão `-beta.N` não pode passar na comparação como maior que a estável do mesmo número (`6.0.0-beta.9 < 6.0.0`), senão a estável nunca chega a quem está no beta (teste na Task 1).
- Um `.sig` enviado depois do feed, ou um feed com o `.sig` de outro arquivo, tem que ser recusado com mensagem que diga o que enviar (testes na Task 2).
- Apagar pelo painel um instalador ou `.sig` que um feed do Tauri aponta tem que ser recusado (teste na Task 2).
- A página `/launcher` sem nenhum feed do Tauri tem que ficar exatamente como hoje (teste na Task 3).

---

## Mapa de arquivos (no `oblyvium-website`)

- Modify `src/lib/launcher/policy.ts` — versões com `-beta.N`.
- Modify `src/lib/launcher/release-keys.ts`, `src/app/api/launcher/ticket/route.ts` — só se a mudança do `policy.ts` não bastar (o texto de erro `use o formato 1.2.3` muda).
- Modify `src/lib/launcher/updates.ts` — feed do Tauri.
- Modify `src/lib/launcher/ci-publish.ts` — feed do Tauri conta como feed no limite de tamanho.
- Modify `infra/launcher-cdn/nginx.conf` — sem cache nos feeds do Tauri.
- Modify `src/lib/launcher/download-page.ts`, `src/components/site/launcher-download.tsx`, `src/app/launcher/page.tsx` — bloco do beta.
- Modify `src/components/launcher/launcher-updates-tab.tsx` — cartões do launcher novo.
- Tests (já existem): `src/lib/launcher/__tests__/{policy,release-keys,updates,download-page}.test.ts`, `src/app/api/launcher/__tests__/launcher-routes.test.ts`.

### Task 1: versões com beta

**Files:**
- Modify: `src/lib/launcher/policy.ts:34-48` (`parseLauncherVersion`, `compareLauncherVersions`), `:100-102` (`setMinLauncherVersion`), `:133-139` (`after`)
- Modify: `src/lib/launcher/release-keys.ts` (mensagem de versão inválida), `src/app/api/launcher/ticket/route.ts` (só se precisar)
- Test: `src/lib/launcher/__tests__/policy.test.ts`, `src/lib/launcher/__tests__/release-keys.test.ts`, `src/app/api/launcher/__tests__/launcher-routes.test.ts`

**Interfaces:**
- Produces: `parseLauncherVersion(v: string): { core: [number, number, number]; beta: number | null } | null` (aceita `x.y.z` e `x.y.z-beta.N`, N até 6 dígitos); `compareLauncherVersions(a, b): number` (mesmo `throw` de hoje para versão inválida); `isBetaVersion(v: string): boolean`. Todo chamador atual que usa a tupla passa para `.core` (`git grep -n parseLauncherVersion`).

- [ ] **Step 1: testes que falham**
  - `compareLauncherVersions`: `6.0.0-beta.2 < 6.0.0-beta.10`, `6.0.0-beta.9 < 6.0.0`, `6.0.0-beta.1 > 5.4.2`, `5.4.2 == 5.4.2`; `6.0.0-rc.1` e `6.0.0-beta` são inválidas (`parseLauncherVersion` → `null`).
  - `feed beta não mexe na versão mínima`: `launcherFeedHooks(db).after("windows", "6.0.0-beta.1")` não grava nada na política (`writeRow` não chamado; linha igual à de antes).
  - `before("windows", "6.0.0-beta.1")` sem chave → 409 `RELEASE_KEY_MISSING`; com chave → passa.
  - `setMinLauncherVersion(db, "6.0.0-beta.1")` → 400 (`Versão inválida: use o formato 1.2.3.`).
  - `registerReleaseKey(db, "6.0.0-beta.1", ...)` com `latest.yml` em `5.4.2` → registra.
  - Rota do ticket: `launcherVersion: "6.0.0-beta.2"` com mínima `5.4.2` e chave registrada → passa da checagem de versão (não 400 nem 426); `launcherVersion: "5.4.1"` com mínima `5.4.2` → 426 como hoje.
  - `vacAtivos` com chave `6.0.0-beta.1` e mínima `5.4.2` → o hash entra.

- [ ] **Step 2: rodar e ver falhar** — `npx vitest run src/lib/launcher src/app/api/launcher`. Esperado: os testes novos falham (beta é `null` hoje e a rota do ticket devolve 400).

- [ ] **Step 3: implementar** em `policy.ts`. O beta vem antes da estável do mesmo `core`; entre betas, `N` numérico. No `after`, `isBetaVersion(version)` retorna antes de ler a política. `setMinLauncherVersion` e `requireCurrentLauncherNow` recusam beta. O texto `use o formato 1.2.3` vira `use o formato 1.2.3 ou 1.2.3-beta.4` onde beta é aceito (`registerReleaseKey`, ticket).

- [ ] **Step 4: rodar a suíte inteira** — `npx vitest run` e `npx tsc --noEmit`. Esperado: tudo verde.

- [ ] **Step 5: commit** — `feat(launcher): versões beta no ticket, nas chaves e na política`.

### Task 2: feed do Tauri

**Files:**
- Modify: `src/lib/launcher/updates.ts`, `src/lib/launcher/ci-publish.ts:57-70` (`assertSizes`)
- Modify: `infra/launcher-cdn/nginx.conf` (bloco novo antes de `location /updates/`)
- Test: `src/lib/launcher/__tests__/updates.test.ts`

**Interfaces:**
- Consumes: Task 1 (`parseLauncherVersion`, `compareLauncherVersions`, `isBetaVersion`).
- Produces:
  - `TAURI_FEEDS = { stable: "latest-tauri.json", beta: "latest-tauri-beta.json" }`; `type TauriChannel = "stable" | "beta"`.
  - `interface TauriFeed { version: string; notes?: string; pub_date?: string; platforms: Record<string, { url: string; signature: string }> }`.
  - `parseTauriFeed(raw: string, name: string): TauriFeed` (400 `BAD_TAURI_FEED` com o que falta).
  - `readTauriFeed(channel: TauriChannel, dir?: string): Promise<TauriFeed | null>`.
  - `isUpdateFeedName` também verdadeiro para os dois nomes (o `ci-publish` passa a tratá-los como feed: 64 KB, regravável).
  - `FeedHooks.before/after` recebem `"windows"` para os feeds do Tauri.
  - `UpdatesListing.tauri: { stable: TauriFeed | null; beta: TauriFeed | null }`.

- [ ] **Step 1: testes que falham** (no estilo dos testes do `latest.yml`, com pasta temporária e `LAUNCHER_HOST` de teste)
  - Nomes: `isAllowedUpdateFileName` aceita `Oblyvium-Launcher-Beta_6.0.0-beta.2_x64-setup.exe.sig`, `Oblyvium-Launcher-Beta.app.tar.gz`, `Oblyvium-Launcher-Beta.app.tar.gz.sig`, `...AppImage.sig`, `latest-tauri.json`, `latest-tauri-beta.json`; recusa `x.sig` sozinho, `latest-tauri-dev.json`.
  - Aceita o feed de beta com `windows-x86_64` apontando para `.exe` presente e `signature` igual ao `.exe.sig` presente; o arquivo fica em `updates/`.
  - Recusa, sem tocar no `.part`: `.exe` ausente → 409 `MISSING_UPDATE_ASSET` (`Envie "<nome>" antes do latest-tauri-beta.json.`); `.sig` ausente → 409 `MISSING_UPDATE_ASSET` com o nome do `.sig`; assinatura diferente do `.sig` → 409 `TAURI_SIGNATURE_MISMATCH`; `url` de outro host ou com subpasta → 409 `TAURI_FEED_BAD_URL`; `darwin-aarch64` apontando para `.exe` → 409 `UPDATE_FEED_WRONG_PLATFORM`; chave de plataforma fora da lista → 400 `BAD_TAURI_FEED`.
  - Versão: `latest-tauri.json` com `6.0.0-beta.1` → 400 `BAD_TAURI_FEED`; feed com versão menor que a publicada nele → 409 `TAURI_FEED_DOWNGRADE`; igual passa.
  - Estável entra no beta: com beta `6.0.0-beta.3` publicado, aceitar `latest-tauri.json` `6.0.0` grava `latest-tauri-beta.json` com o mesmo conteúdo; com beta `6.0.1-beta.1`, o beta não muda.
  - Hooks: `before("windows", "6.0.0-beta.2")` é chamado antes do rename; se lança, o feed não entra.
  - `listUpdates`: `tauri.beta.version === "6.0.0-beta.2"`; o `.exe`, o `.sig` e o feed vêm com `referenced: true`.
  - `deleteUpdateFile` do `.exe` e do `.sig` apontados → 409 `UPDATE_FILE_IN_USE`; dos dois feeds → 400 `CANNOT_DELETE_LATEST_YML` (mensagem genérica ao feed).
  - `receiveCiUpdateChunk("latest-tauri-beta.json", ...)` com `total` acima de 64 KB → 400; reenviar o feed com o mesmo nome não dá `UPDATE_FILE_EXISTS`.

- [ ] **Step 2: rodar e ver falhar** — `npx vitest run src/lib/launcher/__tests__/updates.test.ts`. Esperado: os testes novos falham.

- [ ] **Step 3: implementar** em `updates.ts`: schema zod do feed, validação contra o disco (o `.sig` é lido como texto e comparado com `trim()`), versão, hooks com `"windows"`, rename, depois a cópia para o beta (`writeJsonAtomic`). Nome de arquivo da `url`: `decodeURIComponent` do último segmento, passando por `sanitizeFileName`, igual ao `apkNameOf`. O `UPDATE_FILE_NAME_HINT` cita os nomes novos. `ci-publish.ts` não muda além do que o `isUpdateFeedName` já cobre (conferir `assertSizes` e a checagem de `UPDATE_FILE_EXISTS` no offset 0).

- [ ] **Step 4: nginx** — `location ~ ^/updates/latest-tauri(-beta)?\.json$ { add_header Cache-Control "no-cache" always; try_files $uri =404; }` antes de `location /updates/`. Conferir com `docker run --rm -v ...nginx.conf:/etc/nginx/conf.d/default.conf:ro nginx:alpine nginx -t` se o Docker estiver disponível; senão, ler o bloco ao lado dos existentes.

- [ ] **Step 5: rodar a suíte inteira** — `npx vitest run` e `npx tsc --noEmit`. Esperado: tudo verde.

- [ ] **Step 6: commit** — `feat(launcher): feed do atualizador do Tauri em updates/`.

### Task 3: beta na página e no painel

**Files:**
- Modify: `src/lib/launcher/updates.ts` (`getPublicLauncherDownloads`), `src/lib/launcher/download-page.ts`, `src/components/site/launcher-download.tsx`, `src/app/launcher/page.tsx`, `src/components/launcher/launcher-updates-tab.tsx`
- Test: `src/lib/launcher/__tests__/updates.test.ts`, `src/lib/launcher/__tests__/download-page.test.ts`

**Interfaces:**
- Consumes: Task 2 (`readTauriFeed`, `UpdatesListing.tauri`).
- Produces: `PublicLauncherDownloads.beta: { windows: PublicLauncherDownload | null; macArm64: ...; macX64: ...; linux: ... } | null`; `betaButtons(d: PublicLauncherDownloads): Partial<Record<DownloadPlatform, DownloadButton[]>>`.

- [ ] **Step 1: testes que falham**
  - `getPublicLauncherDownloads` sem feed do Tauri → `beta === null` e o resto igual ao de hoje.
  - Com `latest-tauri-beta.json` `6.0.0-beta.2` (Windows) e sem estável → `beta.windows.version === "6.0.0-beta.2"`, `url` igual à do feed, `sizeBytes` do arquivo em disco; com estável `6.0.0` e beta igual → `beta === null`.
  - `betaButtons`: rótulo `Baixar o beta para Windows`; macOS com os dois botões como hoje (`Mac com Apple Silicon`, `Mac com Intel`); sistema sem arquivo fica de fora.
  - `launcherHeadline` não muda com o beta.

- [ ] **Step 2: rodar e ver falhar** — `npx vitest run src/lib/launcher`. Esperado: falham.

- [ ] **Step 3: implementar.**
  - Página: abaixo do download atual, seção "Versão de teste" com o texto exato: `Estamos testando o launcher novo. Ele instala ao lado do launcher atual, que continua funcionando. Pode ter erros: se algo der errado, volte para o launcher atual e conte para a staff no Discord.` e os botões do beta do sistema da aba escolhida. Sem botões para o sistema, a seção não aparece.
  - Painel: dois cartões novos na faixa de plataformas, `Launcher 6 · estável` e `Launcher 6 · beta`, com a versão e as plataformas do feed (`Windows · macOS · Linux`), ou `Nada publicado`.

- [ ] **Step 4: conferir na tela** — `npm run dev` com um `public/updates` de teste (os arquivos falsos dos testes), abrir `/launcher` e o painel do launcher; captura das duas telas para o Erick. Se o ambiente de dev não subir sem banco, registrar e mostrar só o `/launcher`.

- [ ] **Step 5: rodar a suíte inteira** — `npx vitest run`, `npx tsc --noEmit`, `npm run lint`. Esperado: tudo verde.

- [ ] **Step 6: commit** — `feat(site): beta do launcher novo na página de download e no painel`.

### Task 4: revisão, PR e resultados

- [ ] Revisão final da branch (modelo mais capaz), uma rodada de correções com RED→GREEN.
- [ ] Push da branch e PR no `oblyvium-website` (corpo em pt-BR, com o que a CI da 6c precisa mandar: instaladores sem espaço, `.sig` antes do feed, chave de release antes do feed, ordem estável → beta).
- [ ] Seção "Fase 6b" no `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` do launcher: commits, testes, PR, o que fica para a 6c (Content-Length, `requireSignedVersion`) e para a 6d (5.x com o aviso).
- [ ] Memória atualizada; próximo: 6c (CI).
