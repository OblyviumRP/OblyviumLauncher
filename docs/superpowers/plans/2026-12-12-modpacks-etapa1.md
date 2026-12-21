# Melhorias dos modpacks — etapa 1 (barra lateral, menu, Reparar, tempo de jogo, Discord)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Servidores oficiais fixos na barra lateral com Jogar direto, menu de três pontinhos nos modpacks, Reparar também nos modpacks do jogador, tempo de jogo visível e status do Discord nos modpacks do jogador, com botões.

**Architecture:** Quase tudo é ligação de peças que já existem. No Rust: o `verify_files` (o "Verificar" da 5.x) passa a reparar o modpack do jogador selecionado, refazendo os hashes de Mojang, loader e bibliotecas, e o `discord.rs` ganha botões e a atividade dos modpacks do jogador. Na interface: um componente de menu por item da barra lateral, uma seção nova de servidores oficiais e as ações de modpack (duplicar, excluir) tiradas da página para um hook comum.

**Tech Stack:** Rust (launcher-core, src-tauri, Tauri 2), React 19 + TypeScript + zustand + Radix (`ui/src/components/ui/dropdown-menu.tsx`, `popover.tsx`), vitest.

**Spec:** `docs/superpowers/specs/2026-12-12-melhorias-modpacks-design.md`, itens 9, 1, 3, 7 e 2 (seção "Ordem", etapa 1).

## Decisões do Erick

- 2026-12-12: desenho aprovado; servidores oficiais fixos na barra lateral para facilitar ir jogar (item 9).

## Decisões deste plano

- **Reparar = Verificar.** O `verify_files` já refaz todos os hashes do servidor oficial (`verify::Mode::Full`). Não nasce comando novo: o mesmo comando, com um modpack do jogador selecionado, roda a instalação do modpack (Mojang, loader, bibliotecas, Java) com o cache de verificação esquecido para as pastas dele. Na interface o item se chama **Reparar** no menu e na página do modpack; a página do servidor oficial mantém "Verificar arquivos".
- **Esquecer o cache** só nas pastas do perfil reparado (`common` e a pasta do jogo do modpack), com `VerifyCache::forget_under`; o resto do cache continua valendo.
- **Tempo de jogo** só no cabeçalho da página do modpack. A dica da barra lateral fica de fora: exigiria um campo novo na `ServerInfo`, cujas chaves o teste `distro/view.rs` fixa. Desvio pequeno do desenho, registrado aqui.
- **Discord:** convite em `discord.inviteUrl` da raiz da distribuição (campo novo, que o Erick preenche). Sem ele, só o botão "Baixar o Oblyvium Launcher".
- **Configurações rápidas** desta etapa: memória própria do modpack (`ramMb`) e tela cheia (`fullscreen`). O preset de desempenho entra na etapa 2.
- **Ações de modpack num hook:** `duplicate` e `remove` saem de `ui/src/pages/instance.tsx` para `useInstanceActions()`, usado pela página e pelo menu (mesmo texto de confirmação).

## Global Constraints

- Identificadores em inglês; textos do jogador em pt-BR via `t('…')`, com a chave nova em `ui/src/i18n/en.ts` e `es.ts` (o `npm run build` roda `i18n:check` e falha sem elas).
- Nenhum teste fala com a internet nem com o Discord de verdade (o `discord.rs` já tem o `Stream` falso).
- Ordem das listas é a da fonte (distribuição, e `createdAt desc` nos modpacks); nada de campo numérico de ordem.
- Nada muda no que o servidor aceita: Jogar pela barra é o mesmo `launchGame()` do botão Jogar.
- Botões do Discord: no máximo 2, `label` até 32 caracteres, `url` https.
- Todo item de menu que mexe em arquivos fica desabilitado enquanto `isBusy(launch.state)` (mesma trava da barra lateral hoje).

## Review Focus

- Reparar com o jogo aberto ou com outro Jogar em andamento: o comando não pode começar (já é o `begin()` do `verify_files`; a Task 1 testa o `forget_under`, e o teste manual do Task 5 cobre o clique com o jogo aberto).
- Excluir o modpack que está aberto na tela: volta para `/` e a barra some com o item, sem tela quebrada (Task 4, mesmo fluxo da página).
- Barra recolhida: os oficiais aparecem só como ícone com o nome na dica, e o menu abre pelo clique direito (Task 4).
- Distribuição sem `discord` ou sem `clientId`: nenhum status e nenhum erro, nem no modpack do jogador (teste `instance_activity_without_client_id_is_none`, Task 2).
- Modpack com `playTimeMs` 0 (nunca jogado): o cabeçalho mostra "Nunca jogado", não "0 min" (teste `formats zero as never played`, Task 3).

---

### Task 1: Reparar modpacks do jogador pelo `verify_files`

**Files:**
- Modify: `crates/launcher-core/src/download/cache.rs` (método novo e teste)
- Modify: `src-tauri/src/play.rs` (`run_instance` dividido; `verify_files` com o ramo do modpack)

**Interfaces:**
- Produces: `VerifyCache::forget_under(&mut self, dir: &Path)`; o comando `verify_files` (assinatura igual) passa a reparar o modpack do jogador quando `selected_instance()` é `Some`.
- Produces (interno de `play.rs`): `async fn install_instance(app: &AppHandle, state: &AppState, ev: &Channel<PlayEvent>, cancel: &AtomicBool, id: &str, repair: bool) -> Result<Option<Installed>, UserErr>`, onde `Installed` junta o que o `run_instance` usa depois da instalação (versão resolvida, caminho do Java, índice do `install::install`, `data`, `common`, `game_dir`, `inst`); `Ok(None)` = cancelado.

- [ ] **Step 1: Teste do `forget_under` em `cache.rs`**

```rust
#[test]
fn forget_under_drops_only_entries_inside_the_folder() {
    // grava 3 entradas: <tmp>/a/x.jar, <tmp>/a/sub/y.jar, <tmp>/b/z.jar (record com o metadata real)
    // forget_under(<tmp>/a)
    // hit(a/x.jar) == false, hit(a/sub/y.jar) == false, hit(b/z.jar) == true
    // e <tmp>/ab/w.jar (prefixo de texto igual, pasta diferente) continua hit == true
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core forget_under`
Expected: erro de compilação, `no method named forget_under`.

- [ ] **Step 3: Implementar `forget_under`**

Compara caminho a caminho (`Path::starts_with` sobre `PathBuf::from(key)`), não texto, para `ab/` não cair em `a/`. Marca `dirty` se tirou algo.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core download::cache`
Expected: todos passam.

- [ ] **Step 5: Dividir `run_instance` e ligar o Reparar**

Em `play.rs`, o trecho de `run_instance` do começo até o `install::install` (e o `save` do cache) vira `install_instance(…, repair)`. Com `repair == true`, depois de `VerifyCache::load` e antes do `install::install`, chamar `forget_under(&common)` e `forget_under(&game_dir)`. `run_instance` chama `install_instance(…, false)` e segue igual. No `verify_files`, logo depois do `begin`, se `commands::lock(&state).selected_instance()` for `Some(id)`, rodar `install_instance(…, true)` em vez de `prepare_files`, com o mesmo tratamento de erro e de cancelamento que já existe ali.

- [ ] **Step 6: Conferir tudo**

Run: `cargo test --workspace` e `cargo clippy --workspace -- -D warnings`
Expected: tudo passa, sem aviso.

- [ ] **Step 7: Commit**

```bash
git add crates/launcher-core/src/download/cache.rs src-tauri/src/play.rs
git commit -m "feat(modpacks): Reparar refaz os hashes do modpack do jogador"
```

### Task 2: Discord com botões e nos modpacks do jogador

**Files:**
- Modify: `crates/launcher-core/src/discord.rs` (funções e testes)
- Modify: `src-tauri/src/play.rs` (`launcher_presence` e `run_instance`)

**Interfaces:**
- Produces: `pub fn buttons(distro: &Value) -> Vec<Value>`; `pub fn instance_activity(distro: &Value, name: &str, mc_version: &str, loader: &str, details: &str) -> Option<(String, Value)>`.
- Changes: `activity(distro, server, details)` passa a incluir `"buttons": buttons(distro)` quando a lista não está vazia.

- [ ] **Step 1: Testes em `discord.rs`**

```rust
#[test]
fn buttons_always_have_the_download_and_the_invite_when_present() {
    let d = json!({ "clientId": "1", "inviteUrl": "https://discord.gg/oblyvium" });
    assert_eq!(buttons(&d), vec![
        json!({ "label": "Baixar o Oblyvium Launcher", "url": "https://oblyvium.com.br/launcher" }),
        json!({ "label": "Entrar no Discord", "url": "https://discord.gg/oblyvium" }),
    ]);
    assert_eq!(buttons(&json!({ "clientId": "1" })).len(), 1);
    assert_eq!(buttons(&json!({ "clientId": "1", "inviteUrl": "http://x" })).len(), 1, "só https");
}

#[test]
fn instance_activity_shows_the_modpack() {
    let (id, a) = instance_activity(&json!({ "clientId": "9", "smallImageKey": "logo" }), "Meu pack", "26.4", "fabric", "Jogando Meu pack").unwrap();
    assert_eq!(id, "9");
    assert_eq!(a["details"], "Jogando Meu pack");
    assert_eq!(a["state"], "Minecraft 26.4 · fabric");
    assert_eq!(a["assets"]["small_image"], "logo");
    assert_eq!(a["buttons"].as_array().unwrap().len(), 1);
}

#[test]
fn instance_activity_without_client_id_is_none() {
    assert!(instance_activity(&Value::Null, "x", "1", "vanilla", "No launcher").is_none());
    assert!(instance_activity(&json!({}), "x", "1", "vanilla", "No launcher").is_none());
}
```

Os testes que já existem de `activity` ganham a chave `buttons` no esperado.

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core discord`
Expected: erro de compilação (`buttons`, `instance_activity` não existem).

- [ ] **Step 3: Implementar**

`buttons`: o de download sempre; o de convite se `distro["inviteUrl"]` for string começando com `https://`. `instance_activity`: mesmo `clientId` e `small_image`/`small_text` da distribuição que `activity` usa, sem `large_image`; `state` = `format!("Minecraft {mc_version} · {loader}")`.

- [ ] **Step 4: Ligar no `play.rs`**

`launcher_presence`: se `selected_instance()` for `Some`, usar `instance_activity(&d.raw["discord"], nome, mc, loader, "No launcher")` com os dados de `crate::content::modpack(&data, id)`. `run_instance`: logo depois que o jogo abre, `instance_activity(…, &format!("Jogando {}", inst.name))` com `reset = true`, respeitando `discord_presence`; quando o jogo fecha, o `launcher_presence(&state, true)` que o `sink` já chama volta ao "No launcher".

- [ ] **Step 5: Conferir e commitar**

Run: `cargo test --workspace` e `cargo clippy --workspace -- -D warnings`
Expected: tudo passa.

```bash
git add crates/launcher-core/src/discord.rs src-tauri/src/play.rs
git commit -m "feat(discord): status nos modpacks do jogador e botões de download e convite"
```

### Task 3: Tempo de jogo na página do modpack

**Files:**
- Create: `ui/src/lib/play-time.ts`, `ui/src/lib/play-time.test.ts`
- Modify: `ui/src/pages/instance.tsx` (cabeçalho), `ui/src/i18n/en.ts`, `ui/src/i18n/es.ts`

**Interfaces:**
- Produces: `export function playTimeLabel(ms: number): string` e `export function lastPlayedLabel(iso: string | null, now: Date): string | null`.

- [ ] **Step 1: Testes**

```ts
import { describe, expect, it } from 'vitest'
import { lastPlayedLabel, playTimeLabel } from './play-time'

describe('playTimeLabel', () => {
  it('formats zero as never played', () => expect(playTimeLabel(0)).toBe('Nunca jogado'))
  it('rounds under a minute up to 1 min', () => expect(playTimeLabel(20_000)).toBe('1 min jogado'))
  it('shows minutes', () => expect(playTimeLabel(45 * 60_000)).toBe('45 min jogados'))
  it('shows hours and minutes', () => expect(playTimeLabel((12 * 60 + 30) * 60_000)).toBe('12 h 30 min jogadas'))
  it('drops zero minutes', () => expect(playTimeLabel(3 * 3_600_000)).toBe('3 h jogadas'))
})

describe('lastPlayedLabel', () => {
  const now = new Date('2026-12-12T12:00:00Z')
  it('is null without a date', () => expect(lastPlayedLabel(null, now)).toBeNull())
  it('says today', () => expect(lastPlayedLabel('2026-12-12T08:00:00Z', now)).toBe('último jogo hoje'))
  it('says days ago', () => expect(lastPlayedLabel('2026-12-10T12:00:00Z', now)).toBe('último jogo há 2 dias'))
})
```

Os textos passam por `t()` com placeholders (`t('{h} h {m} min jogadas', …)`); o teste roda com a língua padrão (pt-BR).

- [ ] **Step 2: Rodar e ver falhar**

Run: `cd ui && npx vitest run src/lib/play-time.test.ts`
Expected: falha, módulo não existe.

- [ ] **Step 3: Implementar e mostrar**

`play-time.ts` com as duas funções. No cabeçalho de `instance.tsx`, embaixo do nome, a linha `{playTimeLabel(settings.playTimeMs)}{last && ` · ${last}`}` com o `InstanceSettings` que a página já carrega (`backend().instanceSettings(id)`). Chaves novas em `en.ts` e `es.ts`.

- [ ] **Step 4: Conferir e commitar**

Run: `cd ui && npx vitest run && npm run build`
Expected: testes passam; build (tsc, i18n:check, vite) sem erro.

```bash
git add ui/src/lib/play-time.ts ui/src/lib/play-time.test.ts ui/src/pages/instance.tsx ui/src/i18n/en.ts ui/src/i18n/es.ts
git commit -m "feat(modpacks): tempo de jogo e último jogo na página do modpack"
```

### Task 4: Barra lateral — servidores oficiais e menu de três pontinhos

**Files:**
- Create: `ui/src/components/shared/instance-actions.ts` (hook), `ui/src/components/layout/sidebar-item-menu.tsx`
- Modify: `ui/src/components/layout/sidebar.tsx`, `ui/src/pages/instance.tsx` (usa o hook; botão Reparar na aba Configurações), `ui/src/i18n/en.ts`, `ui/src/i18n/es.ts`

**Interfaces:**
- Consumes: `verify_files` reparando modpacks (Task 1), pelo `useLauncher((s) => s.verifyFiles)` que já existe.
- Produces: `useInstanceActions(): { duplicate(id: string): Promise<void>; remove(id: string, name: string, after?: () => void): Promise<void>; repair(id: string): Promise<void> }` — `repair` faz `selectServer(id)` e `await verifyFiles()`; `duplicate` e `remove` são os de `instance.tsx` hoje, com os mesmos textos e toasts.
- Produces: `SidebarItemMenu({ server, collapsed, children }: { server: ServerInfo; collapsed: boolean; children: ReactNode })` — envolve o botão do item; mostra `⋯` ao passar o mouse e no foco (`group-hover`/`group-focus-within`), abre também no clique direito (essencial com a barra recolhida).

- [ ] **Step 1: Extrair o hook**

Mover `duplicate` e `remove` de `instance.tsx` para `useInstanceActions` e fazer a página usá-lo. `npm run build` passa e a página se comporta igual (mesmos textos de confirmação e toasts).

- [ ] **Step 2: Menu dos modpacks do jogador**

Itens, nesta ordem, com ícones do `lucide-react`: **Jogar** (`selectServer` + `launchGame()`), **Editar** (`selectServer` + `navigate('/perfil?aba=config')`), **Configurações rápidas** (popover com memória própria — o mesmo controle de memória da aba Configurações — e o switch de tela cheia, gravando por `backend().updateInstance(id, { ramMb, fullscreen })`), **Abrir pasta** (`backend().openGameFolder(id, PROFILE_ID)`), separador, **Reparar**, **Duplicar**, separador, **Excluir** (tom de perigo). Com `isBusy(launch.state)`, todos menos Abrir pasta ficam desabilitados.

- [ ] **Step 3: Seção "Servidores oficiais"**

Novo bloco acima de `InstancesNav` em `sidebar.tsx`: título `t('Servidores oficiais')` (mesmo estilo do título "Seus modpacks"), um item por servidor `kind === 'official'` na ordem do store, igual ao item de modpack (ícone, nome, `mcVersion`, bolinha de jogando). Clique: `selectServer(id)` + `navigate('/perfil')`. Botão ▶ à direita, visível no hover/foco, com `aria-label={t('Jogar {name}', { name })}`: `selectServer(id)` e `launchGame()`. Menu de três pontinhos só com **Jogar**, **Reparar** e **Abrir pasta** (`openGameFolder(id, profileId selecionado daquele servidor)`). Barra recolhida: só ícones, com o nome na dica. Sem botão de criar nem de remover.

- [ ] **Step 4: Botão Reparar na página do modpack**

Na aba `config` de `instance.tsx`, ao lado de Duplicar: **Reparar** (`useInstanceActions().repair(id)`), com a dica `t('Confere e baixa de novo os arquivos do Minecraft, do loader e das bibliotecas. Mundos, mods e configs não mudam.')`.

- [ ] **Step 5: Conferir e commitar**

Run: `cd ui && npx vitest run && npm run build`
Expected: passa, sem chave de i18n faltando.

```bash
git add ui/src
git commit -m "feat(sidebar): servidores oficiais fixos e menu de três pontinhos nos modpacks"
```

### Task 5: Teste no app e registro

**Files:**
- Modify: `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` (seção "Melhorias dos modpacks — etapa 1")

- [ ] **Step 1: Rodar o app** (`npm run tauri dev` na raiz do launcher, fora do app do Claude para o jogo abrir) e conferir com o Erick:
  - Oficiais aparecem fixos no topo; ▶ abre o jogo; clique abre o perfil; recolhida mostra só ícones.
  - Menu do modpack: Editar abre a aba Configurações; memória e tela cheia gravam; Duplicar e Excluir funcionam e Excluir com o modpack aberto volta para o início.
  - Reparar num modpack: apagar um `.jar` de `common/libraries` antes; o Reparar baixa de novo e o modpack abre.
  - Reparar com o jogo aberto fica desabilitado.
  - Tempo de jogo aparece e sobe depois de uma partida.
  - Discord aberto: "No launcher" e "Jogando <nome>" num modpack do jogador, com os botões; desligar o status nas configurações apaga.
- [ ] **Step 2: Escrever a seção de resultados** (commits, testes, diferenças aprovadas, o que ficou) e commitar.

```bash
git add docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md
git commit -m "docs: resultados da etapa 1 das melhorias dos modpacks"
```
