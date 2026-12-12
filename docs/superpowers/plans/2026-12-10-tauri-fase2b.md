# Fase 2b — Contas Microsoft e offline no Rust — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Contas no launcher em Tauri como na 5.4.2: entrar com a Microsoft (janela de login), criar conta offline, trocar de conta, renovar a sessão e sair (janela de logout), tudo gravado no `config.json` no mesmo formato da 5.x.

**Architecture:** O `launcher-core` ganha `config/accounts.rs` (o banco de contas da config, no formato da 5.x) e o módulo `auth` (cadeia Microsoft → Xbox → Minecraft com reqwest, mais as regras de renovação do `authmanager.js`). O `src-tauri` ganha `msft.rs` (as duas janelas da Microsoft, que só capturam a URL de retorno) e os comandos de conta. Na interface, `tauri.ts` passa a servir `accounts()`/`selectedAccountId()` de um retrato que cada comando de conta devolve atualizado.

**Tech Stack:** Rust (reqwest 0.13 com `form` e `json`, serde_json com `preserve_order`, tokio nos testes), Tauri 2.13 (`WebviewWindowBuilder::on_navigation`/`on_page_load`), TypeScript (React + zustand, já existentes).

**Fonte de verdade:** `docs/superpowers/notes/2026-12-10-fase2-brief-contas-feeds.md`, parte 1 (contas) e o teste `test/authmanager.test.js`; código da 5.x em `app/assets/js/authmanager.js`, `app/assets/js/configmanager.js`, `app/assets/extension/offline/authmanagerOffline.js`, `index.js:219-326`, `node_modules/helios-core/dist/microsoft/rest/MicrosoftAuth.js` e `ui/src/backend/electron.ts` (`mapAccount`, `accounts`…`logout`).

---

## Escopo

**Dentro:** login Microsoft completo (janela, código, token, XBL, XSTS, Minecraft, perfil), conta offline, troca de conta, renovação da sessão (`validateSelectedAccount`), logout com a janela da Microsoft, `firstLaunch` contando "sem contas", erros com os mesmos títulos e textos da 5.x.

**Fora (de propósito):**
- Token para skins (`mcToken`): vai com as skins, numa fase posterior. A tela de skins continua na simulação.
- Contas Mojang (legado morto da 5.x): continuam aparecendo se existirem na config; validar conta como válida e sair sem chamar o servidor da Mojang (marcado `shortcut:`).
- Trava "Jogo aberto" ao sair da conta: já existe na interface (`account-switcher.tsx`); o jogo só abre na Fase 4.
- Levar a config da 5.x: o Tauri continua com a config própria até a Fase 7.

**Regras que valem para todas as tasks:**
- Nada grava em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. As contas ficam no `config.json` da pasta do launcher em Tauri (`OBLYVIUM_CONFIG_DIR` ou `%APPDATA%\Oblyvium Launcher Tauri`).
- Os tokens ficam em texto no `config.json`, como na 5.x.
- As janelas da Microsoft não têm acesso a comandos do Tauri: `src-tauri/capabilities/default.json` só lista a janela `main`. Não mudar isso.
- Testes nunca chamam a internet: só o servidor de teste em 127.0.0.1.
- Comentários em pt-BR; identificadores em inglês; textos do jogador em pt-BR, iguais aos da 5.x.
- `cargo` não está no PATH do bash: use `/c/Users/Erick/.cargo/bin/cargo.exe` (no PowerShell, `& "$env:USERPROFILE\.cargo\bin\cargo.exe"`). Comandos a partir da raiz da worktree `E:\Oblyvium-Projects\OblyviumLauncher-tauri`.
- Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings` sem erro nem aviso.
- Sem push, sem `git stash`.

## Mapa de arquivos

| Arquivo | Responsabilidade |
|---|---|
| `crates/launcher-core/src/auth/mod.rs` (novo) | Tipos da sessão (`MicrosoftTokens`, `NewAccount`), `login` e `validate` |
| `crates/launcher-core/src/auth/microsoft.rs` (novo) | URLs e cadeia de chamadas da Microsoft, códigos de erro e textos |
| `crates/launcher-core/src/config/accounts.rs` (novo) | `authenticationDatabase`/`selectedAccount` no formato da 5.x |
| `crates/launcher-core/src/testserver.rs` (novo, só teste) | Servidor HTTP de teste por caminho, que guarda os pedidos |
| `crates/launcher-core/src/lib.rs`, `config/mod.rs` | Declaram os módulos novos |
| `src-tauri/src/msft.rs` (novo) | Janelas de login e logout da Microsoft |
| `src-tauri/src/commands.rs`, `src-tauri/src/main.rs` | Comandos de conta e `firstLaunch` com contas |
| `ui/src/backend/tauri.ts` | Métodos de conta do contrato |

---

### Task 1: Contas na config

**Files:**
- Create: `crates/launcher-core/src/auth/mod.rs`
- Create: `crates/launcher-core/src/config/accounts.rs`
- Modify: `crates/launcher-core/src/lib.rs` (adicionar `pub mod auth;`)
- Modify: `crates/launcher-core/src/config/mod.rs` (adicionar `pub mod accounts;` junto dos outros `pub mod`)

- [ ] **Step 1: Tipos da sessão**

Criar `crates/launcher-core/src/auth/mod.rs`:

```rust
//! Contas da Microsoft: login e renovação da sessão (authmanager.js da 5.x).

/// Tokens de uma conta Microsoft; datas em milissegundos desde 1970, como a 5.x grava.
#[derive(Debug, Clone, PartialEq)]
pub struct MicrosoftTokens {
    pub mc_access: String,
    pub mc_expires_at: i64,
    pub ms_access: String,
    pub ms_refresh: String,
    pub ms_expires_at: i64,
}

/// Conta que acabou de entrar: id e nome do perfil do Minecraft mais os tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAccount {
    pub uuid: String,
    pub name: String,
    pub tokens: MicrosoftTokens,
}
```

Em `crates/launcher-core/src/lib.rs`, adicionar `pub mod auth;` (ordem alfabética: antes de `pub mod config;`).

- [ ] **Step 2: Testes que falham**

Criar `crates/launcher-core/src/config/accounts.rs` só com os testes por enquanto (o `use super::*;` vai falhar até o Step 4):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use serde_json::json;

    fn tokens() -> MicrosoftTokens {
        MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: 2000, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: 3000 }
    }

    fn new_account(uuid: &str, name: &str) -> NewAccount {
        NewAccount { uuid: uuid.into(), name: name.into(), tokens: tokens() }
    }

    #[test]
    fn microsoft_account_has_the_5x_shape_and_is_selected() {
        let mut c = test_config(json!({}));
        let info = c.add_microsoft_account(&new_account("abc", " Jogador "));
        assert_eq!(info, AccountInfo { id: "abc".into(), name: "Jogador".into(), kind: "microsoft" });
        assert_eq!(c.value()["selectedAccount"], "abc");
        // Mesma ordem de chaves que o addMicrosoftAuthAccount da 5.x.
        assert_eq!(
            serde_json::to_string(&c.value()["authenticationDatabase"]["abc"]).unwrap(),
            r#"{"type":"microsoft","accessToken":"MC","username":"Jogador","uuid":"abc","displayName":"Jogador","expiresAt":2000,"microsoft":{"access_token":"MS","refresh_token":"RT","expires_at":3000}}"#
        );
    }

    #[test]
    fn offline_uuids_count_up_from_the_5x_base() {
        let mut c = test_config(json!({}));
        let a = c.add_offline_account("Steve");
        let b = c.add_offline_account("Alex");
        assert_eq!(a.id, "00000000-0000-0000-0000-100000000000");
        assert_eq!(b.id, "00000000-0000-0000-0000-100000000001");
        assert_eq!(b.kind, "offline");
        assert_eq!(c.value()["selectedAccount"], b.id.as_str());
        assert_eq!(
            serde_json::to_string(&c.value()["authenticationDatabase"][&a.id]).unwrap(),
            r#"{"type":"offline","accessToken":"anything_here","username":"Steve","uuid":"00000000-0000-0000-0000-100000000000","displayName":"Steve"}"#
        );
    }

    #[test]
    fn removing_the_selected_account_moves_to_the_first_left() {
        let mut c = test_config(json!({}));
        let a = c.add_offline_account("Steve");
        let b = c.add_offline_account("Alex");
        assert!(c.remove_account(&b.id));
        assert_eq!(c.value()["selectedAccount"], a.id.as_str());
    }

    #[test]
    fn removing_the_last_account_clears_selection_and_client_token() {
        let mut c = test_config(json!({"clientToken": "x"}));
        let a = c.add_offline_account("Steve");
        assert!(c.remove_account(&a.id));
        assert!(c.value()["selectedAccount"].is_null());
        assert!(c.value()["clientToken"].is_null());
        assert!(!c.has_accounts());
    }

    #[test]
    fn removing_an_unknown_account_changes_nothing() {
        let mut c = test_config(json!({}));
        let a = c.add_offline_account("Steve");
        assert!(!c.remove_account("outra"));
        assert_eq!(c.value()["selectedAccount"], a.id.as_str());
    }

    #[test]
    fn removing_keeps_the_order_of_the_others() {
        let mut c = test_config(json!({}));
        let a = c.add_offline_account("Steve");
        let b = c.add_offline_account("Alex");
        let d = c.add_offline_account("Zoe");
        c.remove_account(&a.id);
        let ids: Vec<_> = c.accounts().list.into_iter().map(|x| x.id).collect();
        assert_eq!(ids, vec![b.id, d.id]);
    }

    #[test]
    fn selecting_an_unknown_account_does_nothing() {
        let mut c = test_config(json!({}));
        let a = c.add_offline_account("Steve");
        c.select_account("outra");
        assert_eq!(c.accounts().selected, Some(a.id));
    }

    #[test]
    fn view_maps_kinds_and_names_like_map_account() {
        let c = test_config(json!({
            "selectedAccount": "m",
            "authenticationDatabase": {
                "m": {"type": "mojang", "username": "velho@x.com", "uuid": "m"},
                "o": {"type": "offline", "username": "a", "uuid": "o", "displayName": "Steve"}
            }
        }));
        let v = c.accounts();
        assert_eq!(v.selected.as_deref(), Some("m"));
        assert_eq!(v.list[0], AccountInfo { id: "m".into(), name: "velho@x.com".into(), kind: "mojang" });
        assert_eq!(v.list[1], AccountInfo { id: "o".into(), name: "Steve".into(), kind: "offline" });
    }

    #[test]
    fn broken_database_reads_empty_and_is_replaced_on_write() {
        let mut c = test_config(json!({"authenticationDatabase": "quebrado"}));
        assert!(c.accounts().list.is_empty());
        assert!(c.selected_account().is_none());
        c.add_offline_account("Steve");
        assert_eq!(c.accounts().list.len(), 1);
    }

    #[test]
    fn update_changes_only_the_tokens() {
        let mut c = test_config(json!({}));
        c.add_microsoft_account(&new_account("abc", "Jogador"));
        let t = MicrosoftTokens { mc_access: "MC2".into(), mc_expires_at: 5, ms_access: "MS2".into(), ms_refresh: "RT2".into(), ms_expires_at: 6 };
        c.update_microsoft_account("abc", &t);
        c.update_microsoft_account("sumiu", &t);
        let a = &c.value()["authenticationDatabase"]["abc"];
        assert_eq!(a["accessToken"], "MC2");
        assert_eq!(a["expiresAt"], 5);
        assert_eq!(a["microsoft"], json!({"access_token": "MS2", "refresh_token": "RT2", "expires_at": 6}));
        assert_eq!(a["displayName"], "Jogador");
        assert_eq!(c.accounts().list.len(), 1);
    }
}
```

Em `crates/launcher-core/src/config/mod.rs`, adicionar `pub mod accounts;` antes de `pub mod java;`.

- [ ] **Step 3: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core config::accounts`
Expected: erro de compilação (`AccountInfo`, `add_microsoft_account`… não existem).

- [ ] **Step 4: Implementação**

No topo de `crates/launcher-core/src/config/accounts.rs`, antes dos testes:

```rust
//! Contas salvas na config (configmanager.js: `authenticationDatabase` e `selectedAccount`), no formato da 5.x.

use super::Config;
use crate::auth::{MicrosoftTokens, NewAccount};
use serde::Serialize;
use serde_json::{json, Map, Value};

/// Uma conta como a interface mostra (AccountInfo do types.ts).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct AccountInfo {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
}

/// Todas as contas, na ordem em que foram adicionadas, e a selecionada.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct AccountsView {
    pub list: Vec<AccountInfo>,
    pub selected: Option<String>,
}

const OFFLINE_UUID_BASE: &str = "00000000-0000-0000-0000-";
const OFFLINE_UUID_FIRST: u64 = 100_000_000_000;

/// electron.ts mapAccount.
fn info(a: &Value) -> AccountInfo {
    let name = a["displayName"].as_str().or(a["username"].as_str()).unwrap_or_default();
    let kind = match a["type"].as_str() {
        Some("microsoft") => "microsoft",
        Some("offline") => "offline",
        _ => "mojang",
    };
    AccountInfo { id: a["uuid"].as_str().unwrap_or_default().to_string(), name: name.to_string(), kind }
}

impl Config {
    fn accounts_db(&self) -> Option<&Map<String, Value>> {
        self.value["authenticationDatabase"].as_object()
    }

    /// O banco de contas para alterar; um valor que não é objeto vira `{}` (na 5.x quebraria).
    fn accounts_db_mut(&mut self) -> &mut Map<String, Value> {
        if !self.value["authenticationDatabase"].is_object() {
            self.value["authenticationDatabase"] = json!({});
        }
        self.value["authenticationDatabase"].as_object_mut().expect("acabou de virar objeto")
    }

    /// configmanager.js getAuthAccount.
    pub fn account(&self, uuid: &str) -> Option<&Value> {
        self.accounts_db()?.get(uuid).filter(|a| !a.is_null())
    }

    /// configmanager.js getSelectedAccount.
    pub fn selected_account(&self) -> Option<&Value> {
        self.account(self.value["selectedAccount"].as_str()?)
    }

    pub fn has_accounts(&self) -> bool {
        self.accounts_db().is_some_and(|db| !db.is_empty())
    }

    pub fn accounts(&self) -> AccountsView {
        let list = self.accounts_db().map(|db| db.values().map(info).collect()).unwrap_or_default();
        AccountsView { list, selected: self.selected_account().map(|a| info(a).id) }
    }

    /// setSelectedAccount: conta desconhecida não muda nada.
    pub fn select_account(&mut self, uuid: &str) {
        if self.account(uuid).is_some() {
            self.value["selectedAccount"] = uuid.into();
        }
    }

    /// addMicrosoftAuthAccount: grava e seleciona.
    pub fn add_microsoft_account(&mut self, a: &NewAccount) -> AccountInfo {
        let name = a.name.trim();
        let t = &a.tokens;
        let acc = json!({
            "type": "microsoft",
            "accessToken": t.mc_access,
            "username": name,
            "uuid": a.uuid.trim(),
            "displayName": name,
            "expiresAt": t.mc_expires_at,
            "microsoft": {"access_token": t.ms_access, "refresh_token": t.ms_refresh, "expires_at": t.ms_expires_at},
        });
        let out = info(&acc);
        self.value["selectedAccount"] = a.uuid.as_str().into();
        self.accounts_db_mut().insert(a.uuid.clone(), acc);
        out
    }

    /// updateMicrosoftAuthAccount; uma conta que saiu no meio da renovação é ignorada.
    pub fn update_microsoft_account(&mut self, uuid: &str, t: &MicrosoftTokens) {
        let Some(acc) = self.accounts_db_mut().get_mut(uuid).filter(|a| a.is_object()) else {
            return;
        };
        acc["accessToken"] = t.mc_access.as_str().into();
        acc["expiresAt"] = t.mc_expires_at.into();
        if !acc["microsoft"].is_object() {
            acc["microsoft"] = json!({});
        }
        acc["microsoft"]["access_token"] = t.ms_access.as_str().into();
        acc["microsoft"]["refresh_token"] = t.ms_refresh.as_str().into();
        acc["microsoft"]["expires_at"] = t.ms_expires_at.into();
    }

    /// authmanagerOffline.js addOfflineAccount: uuid fixo com contador, tipo offline, selecionada.
    pub fn add_offline_account(&mut self, name: &str) -> AccountInfo {
        let db = self.accounts_db_mut();
        let mut n = OFFLINE_UUID_FIRST;
        while db.get(&format!("{OFFLINE_UUID_BASE}{n}")).is_some_and(|a| !a.is_null()) {
            n += 1;
        }
        let uuid = format!("{OFFLINE_UUID_BASE}{n}");
        let name = name.trim();
        let acc = json!({"type": "offline", "accessToken": "anything_here", "username": name, "uuid": uuid, "displayName": name});
        let out = info(&acc);
        db.insert(uuid.clone(), acc);
        self.value["selectedAccount"] = uuid.into();
        out
    }

    /// removeAuthAccount: a selecionada passa para a primeira que sobrou; sem nenhuma, limpa também o `clientToken`.
    pub fn remove_account(&mut self, uuid: &str) -> bool {
        if self.account(uuid).is_none() {
            return false;
        }
        let db = self.accounts_db_mut();
        // shift_remove mantém a ordem das outras, como o `delete` do JS.
        db.shift_remove(uuid);
        let first = db.keys().next().cloned();
        if self.value["selectedAccount"].as_str() == Some(uuid) {
            match first {
                Some(k) => self.value["selectedAccount"] = k.into(),
                None => {
                    self.value["selectedAccount"] = Value::Null;
                    self.value["clientToken"] = Value::Null;
                }
            }
        }
        true
    }
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core config::accounts`
Expected: 10 passed.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/auth/mod.rs crates/launcher-core/src/config/accounts.rs crates/launcher-core/src/lib.rs crates/launcher-core/src/config/mod.rs
git commit -m "feat(core): contas na config no formato da 5.x" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Cadeia da Microsoft

**Files:**
- Create: `crates/launcher-core/src/testserver.rs`
- Create: `crates/launcher-core/src/auth/microsoft.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`#[cfg(test)] mod testserver;`)
- Modify: `crates/launcher-core/src/auth/mod.rs` (`pub mod microsoft;`)
- Modify: `crates/launcher-core/Cargo.toml` (features do reqwest)

- [ ] **Step 1: Features do reqwest**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe add -p launcher-core reqwest@0.13 --features form,json`
Expected: `reqwest = { version = "0.13", features = ["form", "json"] }` no `Cargo.toml`.

- [ ] **Step 2: Servidor de teste**

Criar `crates/launcher-core/src/testserver.rs`:

```rust
//! Servidor HTTP de teste em 127.0.0.1: responde por caminho e guarda os pedidos.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    /// Nomes em minúsculas.
    pub headers: HashMap<String, String>,
    pub body: String,
}

pub struct Server {
    pub base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

/// `routes`: caminho sem query → (status, corpo JSON). Caminho sem rota responde 404 com corpo vazio.
pub fn serve(routes: &[(&str, u16, &str)]) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: HashMap<String, (u16, String)> =
        routes.iter().map(|(p, s, b)| (p.to_string(), (*s, b.to_string()))).collect();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut reader = BufReader::new(&s);
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let target = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) <= 2 {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let len = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut body = vec![0; len];
            let _ = reader.read_exact(&mut body);
            drop(reader);
            let path = target.split('?').next().unwrap_or("").to_string();
            let (status, resp) = routes.get(&path).cloned().unwrap_or((404, String::new()));
            log.lock().unwrap().push(Request { path, headers, body: String::from_utf8_lossy(&body).into() });
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                resp.len()
            );
        }
    });
    Server { base, requests }
}

/// Endereço onde ninguém escuta.
pub fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
```

Em `crates/launcher-core/src/lib.rs`, adicionar no fim:

```rust
#[cfg(test)]
mod testserver;
```

- [ ] **Step 3: Testes que falham**

Em `crates/launcher-core/src/auth/mod.rs`, adicionar logo depois do comentário do topo: `pub mod microsoft;`

Criar `crates/launcher-core/src/auth/microsoft.rs` só com os testes:

```rust
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve};

    pub(crate) const TOKEN: &str = r#"{"access_token":"MS","refresh_token":"RT","expires_in":3600}"#;
    const XBL: &str = r#"{"Token":"XBL"}"#;
    const XSTS: &str = r#"{"Token":"XSTS","DisplayClaims":{"xui":[{"uhs":"UHS"}]}}"#;
    const MC: &str = r#"{"access_token":"MC","expires_in":86400}"#;
    const PROFILE: &str = r#"{"id":"0123abcd","name":"Jogador"}"#;

    /// Todas as etapas respondendo bem; `token` e `profile` trocáveis.
    pub(crate) fn routes(token: (u16, &'static str), profile: (u16, &'static str)) -> Vec<(&'static str, u16, &'static str)> {
        vec![
            ("/consumers/oauth2/v2.0/token", token.0, token.1),
            ("/user/authenticate", 200, XBL),
            ("/xsts/authorize", 200, XSTS),
            ("/authentication/login_with_xbox", 200, MC),
            ("/minecraft/profile", profile.0, profile.1),
        ]
    }

    #[tokio::test]
    async fn full_chain_sends_what_helios_sends() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let ep = Endpoints::at(&srv.base);
        let client = client().unwrap();
        let ms = ms_token(&client, &ep, Grant::Code("abc")).await.unwrap();
        assert_eq!((ms.access_token.as_str(), ms.refresh_token.as_str(), ms.expires_in), ("MS", "RT", 3600));
        let mc = minecraft(&client, &ep, &ms.access_token).await.unwrap();
        assert_eq!((mc.access_token.as_str(), mc.expires_in, mc.id.as_str(), mc.name.as_str()), ("MC", 86400, "0123abcd", "Jogador"));

        let r = srv.requests();
        assert!(r[0].body.contains("code=abc") && r[0].body.contains("grant_type=authorization_code"), "{}", r[0].body);
        assert!(r[0].body.contains(&format!("client_id={CLIENT_ID}")));
        assert!(r[0].body.contains("scope=XboxLive.signin+offline_access"), "{}", r[0].body);
        let xbl: Value = serde_json::from_str(&r[1].body).unwrap();
        assert_eq!(xbl["Properties"]["RpsTicket"], "d=MS");
        assert_eq!(xbl["RelyingParty"], "http://auth.xboxlive.com");
        let xsts: Value = serde_json::from_str(&r[2].body).unwrap();
        assert_eq!(xsts["Properties"]["UserTokens"], json!(["XBL"]));
        assert_eq!(xsts["RelyingParty"], "rp://api.minecraftservices.com/");
        let login: Value = serde_json::from_str(&r[3].body).unwrap();
        assert_eq!(login["identityToken"], "XBL3.0 x=UHS;XSTS");
        assert_eq!(r[4].headers["authorization"], "Bearer MC");
    }

    #[tokio::test]
    async fn refresh_grant_sends_the_refresh_token() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        ms_token(&client().unwrap(), &Endpoints::at(&srv.base), Grant::Refresh("velho")).await.unwrap();
        let body = &srv.requests()[0].body;
        assert!(body.contains("refresh_token=velho") && body.contains("grant_type=refresh_token"), "{body}");
    }

    #[tokio::test]
    async fn missing_profile_is_no_profile() {
        let srv = serve(&routes((200, TOKEN), (404, "")));
        let e = minecraft(&client().unwrap(), &Endpoints::at(&srv.base), "MS").await.unwrap_err();
        assert_eq!((e.code, e.status), (ErrorCode::NoProfile, Some(404)));
        assert!(e.rejected());
    }

    #[tokio::test]
    async fn xerr_codes_become_the_5x_errors() {
        for (xerr, code) in [
            ("2148916233", ErrorCode::NoXboxAccount),
            ("2148916235", ErrorCode::XblBanned),
            ("2148916238", ErrorCode::Under18),
            ("1", ErrorCode::Unknown),
        ] {
            let body: &'static str = Box::leak(format!(r#"{{"XErr":{xerr}}}"#).into_boxed_str());
            let mut r = routes((200, TOKEN), (200, PROFILE));
            r[2] = ("/xsts/authorize", 401, body);
            let srv = serve(&r);
            let e = minecraft(&client().unwrap(), &Endpoints::at(&srv.base), "MS").await.unwrap_err();
            assert_eq!((e.code, e.status), (code, Some(401)), "XErr {xerr}");
        }
    }

    #[tokio::test]
    async fn network_failure_is_unknown_without_status() {
        let e = ms_token(&client().unwrap(), &Endpoints::at(&dead_base()), Grant::Code("abc")).await.unwrap_err();
        assert_eq!((e.code, e.status), (ErrorCode::Unknown, None));
        assert!(!e.rejected());
    }

    #[test]
    fn only_a_4xx_that_is_not_429_is_a_rejection() {
        let e = |status| AuthError { code: ErrorCode::Unknown, status };
        assert!(!e(None).rejected());
        assert!(!e(Some(503)).rejected());
        assert!(!e(Some(429)).rejected());
        assert!(e(Some(400)).rejected());
        assert!(e(Some(401)).rejected());
    }

    #[test]
    fn expiry_keeps_ten_seconds_of_margin() {
        assert_eq!(expiry(1_000_000, 3600), 1_000_000 + 3_590_000);
    }

    #[test]
    fn login_url_is_the_one_from_index_js() {
        assert_eq!(
            login_url(),
            "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id=11153cff-935f-46ae-a84c-5481276db0e7&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri=https://login.microsoftonline.com/common/oauth2/nativeclient"
        );
    }
}
```

- [ ] **Step 4: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core auth::microsoft`
Expected: erro de compilação (`Endpoints`, `ms_token`… não existem).

- [ ] **Step 5: Implementação**

No topo de `crates/launcher-core/src/auth/microsoft.rs`, antes dos testes:

```rust
//! Da conta Microsoft à sessão do Minecraft (helios-core MicrosoftAuth.js e authmanager.js da 5.x).

use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

/// Id público do app no Azure, o mesmo da 5.x (ipcconstants.js).
pub const CLIENT_ID: &str = "11153cff-935f-46ae-a84c-5481276db0e7";
/// Página para onde a Microsoft leva depois do login, com `code` ou `error` na query.
pub const REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
const SCOPE: &str = "XboxLive.signin offline_access";
pub const LOGOUT_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/logout";
/// Página para onde a Microsoft leva quando terminou de sair.
pub const LOGOUT_DONE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/logoutsession";

/// Página que a janela de login abre (index.js da 5.x).
pub fn login_url() -> String {
    format!(
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id={CLIENT_ID}&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri={REDIRECT_URI}"
    )
}

/// Endereços das cinco chamadas.
pub struct Endpoints {
    pub token: String,
    pub xbl: String,
    pub xsts: String,
    pub mc_login: String,
    pub profile: String,
}

impl Endpoints {
    pub fn live() -> Self {
        Self::hosts(
            "https://login.microsoftonline.com",
            "https://user.auth.xboxlive.com",
            "https://xsts.auth.xboxlive.com",
            "https://api.minecraftservices.com",
        )
    }

    /// Tudo no mesmo servidor, com os mesmos caminhos: para testes.
    pub fn at(base: &str) -> Self {
        Self::hosts(base, base, base, base)
    }

    fn hosts(login: &str, xbl: &str, xsts: &str, mc: &str) -> Self {
        Endpoints {
            token: format!("{login}/consumers/oauth2/v2.0/token"),
            xbl: format!("{xbl}/user/authenticate"),
            xsts: format!("{xsts}/xsts/authorize"),
            mc_login: format!("{mc}/authentication/login_with_xbox"),
            profile: format!("{mc}/minecraft/profile"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    Unknown,
    NoProfile,
    NoXboxAccount,
    XblBanned,
    Under18,
}

#[derive(Debug)]
pub struct AuthError {
    pub code: ErrorCode,
    /// Status da resposta de erro; `None` em falha de rede ou resposta que não deu para ler.
    pub status: Option<u16>,
}

impl AuthError {
    fn unknown() -> Self {
        AuthError { code: ErrorCode::Unknown, status: None }
    }

    /// authmanager.js microsoftFlowError: só um 4xx que não é 429 é a Microsoft recusando; rede, 5xx e 429 não.
    pub fn rejected(&self) -> bool {
        matches!(self.status, Some(s) if (400..500).contains(&s) && s != 429)
    }

    /// Como a 5.x mostra (en_US.toml [js.auth.microsoft.error] depois do stripTags do electron.ts).
    pub fn title(&self) -> &'static str {
        match self.code {
            ErrorCode::NoProfile => "Erro Durante o Login:Perfil Não Configurado",
            ErrorCode::NoXboxAccount => "Erro Durante o Login:Sem Conta Xbox",
            ErrorCode::XblBanned => "Erro Durante o Login:Xbox Live Indisponível",
            ErrorCode::Under18 => "Erro Durante o Login:Aprovação Parental Necessária",
            ErrorCode::Unknown => "Erro Desconhecido Durante o Login",
        }
    }

    pub fn description(&self) -> &'static str {
        match self.code {
            ErrorCode::NoProfile => "Sua conta Microsoft ainda não possui um perfil Minecraft configurado. Se você comprou o jogo recentemente ou o resgatou via Xbox Game Pass, configure seu perfil em Minecraft.net.",
            ErrorCode::NoXboxAccount => "Sua conta Microsoft não possui uma conta Xbox associada.",
            ErrorCode::XblBanned => "Sua conta Microsoft é de um país onde o Xbox Live não está disponível ou está banido.",
            ErrorCode::Under18 => "Contas de usuários menores de 18 anos devem ser adicionadas a uma Família por um adulto.",
            ErrorCode::Unknown => "Ocorreu um erro desconhecido. Consulte o console para mais detalhes.",
        }
    }
}

/// Cliente das chamadas de conta.
/// shortcut: a 5.x não tinha prazo; 30 s só evita esperar para sempre, e falha de rede não derruba a conta.
pub fn client() -> Result<Client, AuthError> {
    Client::builder().timeout(Duration::from_secs(30)).build().map_err(|_| AuthError::unknown())
}

/// authmanager.js calculateExpiryDate: dez segundos de folga.
pub fn expiry(now_ms: i64, expires_in_s: i64) -> i64 {
    now_ms + (expires_in_s - 10) * 1000
}

pub enum Grant<'a> {
    Code(&'a str),
    Refresh(&'a str),
}

pub struct MsToken {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

pub struct McSession {
    pub access_token: String,
    pub expires_in: i64,
    pub id: String,
    pub name: String,
}

#[derive(PartialEq)]
enum Step {
    Other,
    Profile,
}

/// Manda o pedido e lê o JSON; resposta de erro vira o código da 5.x (handleGotError do helios).
async fn call(req: reqwest::RequestBuilder, step: Step) -> Result<Value, AuthError> {
    let res = req.send().await.map_err(|_| AuthError::unknown())?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return if body.is_object() { Ok(body) } else { Err(AuthError::unknown()) };
    }
    let code = if step == Step::Profile && status == 404 {
        ErrorCode::NoProfile
    } else {
        match body["XErr"].as_u64() {
            Some(2148916233) => ErrorCode::NoXboxAccount,
            Some(2148916235) => ErrorCode::XblBanned,
            Some(2148916238) => ErrorCode::Under18,
            _ => ErrorCode::Unknown,
        }
    };
    Err(AuthError { code, status: Some(status) })
}

fn text(v: &Value, key: &str) -> Result<String, AuthError> {
    v[key].as_str().map(str::to_string).ok_or_else(AuthError::unknown)
}

fn seconds(v: &Value, key: &str) -> Result<i64, AuthError> {
    v[key].as_i64().or_else(|| v[key].as_f64().map(|f| f as i64)).ok_or_else(AuthError::unknown)
}

/// Token da Microsoft, pelo código da janela de login ou pelo refresh token.
pub async fn ms_token(client: &Client, ep: &Endpoints, grant: Grant<'_>) -> Result<MsToken, AuthError> {
    let (key, value, grant_type) = match grant {
        Grant::Code(c) => ("code", c, "authorization_code"),
        Grant::Refresh(r) => ("refresh_token", r, "refresh_token"),
    };
    let form = [("client_id", CLIENT_ID), ("scope", SCOPE), ("redirect_uri", REDIRECT_URI), (key, value), ("grant_type", grant_type)];
    let v = call(client.post(&ep.token).form(&form), Step::Other).await?;
    Ok(MsToken { access_token: text(&v, "access_token")?, refresh_token: text(&v, "refresh_token")?, expires_in: seconds(&v, "expires_in")? })
}

/// XBL, XSTS, token do Minecraft e perfil, a partir do token de acesso da Microsoft.
pub async fn minecraft(client: &Client, ep: &Endpoints, ms_access: &str) -> Result<McSession, AuthError> {
    let post = |url: &str, body: Value| client.post(url).header("Accept", "application/json").json(&body);
    let xbl = call(
        post(&ep.xbl, json!({
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_access}")},
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        })),
        Step::Other,
    )
    .await?;
    let xsts = call(
        post(&ep.xsts, json!({
            "Properties": {"SandboxId": "RETAIL", "UserTokens": [text(&xbl, "Token")?]},
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        })),
        Step::Other,
    )
    .await?;
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().ok_or_else(AuthError::unknown)?;
    let mc = call(post(&ep.mc_login, json!({"identityToken": format!("XBL3.0 x={uhs};{}", text(&xsts, "Token")?)})), Step::Other).await?;
    let access_token = text(&mc, "access_token")?;
    let profile = call(client.get(&ep.profile).bearer_auth(&access_token), Step::Profile).await?;
    Ok(McSession { expires_in: seconds(&mc, "expires_in")?, id: text(&profile, "id")?, name: text(&profile, "name")?, access_token })
}
```

- [ ] **Step 6: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core auth::microsoft`
Expected: 8 passed.

- [ ] **Step 7: Commit**

```bash
git add Cargo.lock crates/launcher-core/Cargo.toml crates/launcher-core/src/lib.rs crates/launcher-core/src/testserver.rs crates/launcher-core/src/auth/mod.rs crates/launcher-core/src/auth/microsoft.rs
git commit -m "feat(core): cadeia de login da Microsoft como no helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Login e renovação da sessão

**Files:**
- Modify: `crates/launcher-core/src/auth/mod.rs`

- [ ] **Step 1: Testes que falham**

No fim de `crates/launcher-core/src/auth/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::microsoft::tests::{routes, TOKEN};
    use super::*;
    use crate::testserver::{dead_base, serve};
    use serde_json::json;

    const NOW: i64 = 1_792_004_400_000;
    const PROFILE: &str = r#"{"id":"0123abcd","name":"Jogador"}"#;

    /// Conta com os dois tokens vencidos, como o expiredAccount() do authmanager.test.js.
    fn expired() -> Value {
        json!({"type": "microsoft", "accessToken": "mc", "username": "Jogador", "uuid": "uuid", "displayName": "Jogador",
               "expiresAt": 0, "microsoft": {"access_token": "ms", "refresh_token": "refresh", "expires_at": 0}})
    }

    async fn run(account: &Value, base: &str) -> Validation {
        validate(&microsoft::client().unwrap(), &Endpoints::at(base), account, NOW).await
    }

    #[tokio::test]
    async fn network_failure_keeps_the_account_valid() {
        assert_eq!(run(&expired(), &dead_base()).await, Validation::Valid);
    }

    #[tokio::test]
    async fn server_error_or_429_keeps_the_account_valid() {
        for status in [503, 429] {
            let srv = serve(&routes((status, "{}"), (200, PROFILE)));
            assert_eq!(run(&expired(), &srv.base).await, Validation::Valid, "status {status}");
        }
    }

    #[tokio::test]
    async fn token_refused_by_microsoft_expires_the_account() {
        let srv = serve(&routes((400, r#"{"error":"invalid_grant"}"#), (200, PROFILE)));
        assert_eq!(run(&expired(), &srv.base).await, Validation::Expired);
    }

    #[tokio::test]
    async fn token_still_valid_makes_no_call() {
        let srv = serve(&[]);
        let mut a = expired();
        a["expiresAt"] = (NOW + 1).into();
        assert_eq!(run(&a, &srv.base).await, Validation::Valid);
        assert!(srv.requests().is_empty());
    }

    #[tokio::test]
    async fn only_minecraft_expired_keeps_the_microsoft_tokens() {
        let srv = serve(&routes((500, "{}"), (200, PROFILE)));
        let mut a = expired();
        a["microsoft"]["expires_at"] = (NOW + 1).into();
        let t = MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "ms".into(), ms_refresh: "refresh".into(), ms_expires_at: NOW + 1 };
        assert_eq!(run(&a, &srv.base).await, Validation::Refreshed(t));
        assert!(srv.requests().iter().all(|r| r.path != "/consumers/oauth2/v2.0/token"));
        assert!(srv.requests()[0].body.contains("d=ms"));
    }

    #[tokio::test]
    async fn microsoft_expired_refreshes_everything() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let t = MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: NOW + 3_590_000 };
        assert_eq!(run(&expired(), &srv.base).await, Validation::Refreshed(t));
        assert!(srv.requests()[0].body.contains("refresh_token=refresh"));
    }

    #[tokio::test]
    async fn offline_and_missing_dates_are_valid() {
        assert_eq!(run(&json!({"type": "offline"}), &dead_base()).await, Validation::Valid);
        // Como no JS: `now >= undefined` é falso, então sem data a sessão não venceu.
        assert_eq!(run(&json!({"type": "microsoft"}), &dead_base()).await, Validation::Valid);
    }

    #[tokio::test]
    async fn login_builds_the_new_account() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let a = login(&microsoft::client().unwrap(), &Endpoints::at(&srv.base), "abc", NOW).await.unwrap();
        assert_eq!(a.uuid, "0123abcd");
        assert_eq!(a.name, "Jogador");
        assert_eq!(a.tokens, MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: NOW + 3_590_000 });
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core auth::tests`
Expected: erro de compilação (`validate`, `login`, `Validation` não existem).

- [ ] **Step 3: Implementação**

Em `crates/launcher-core/src/auth/mod.rs`, depois de `pub mod microsoft;` e dos tipos da Task 1:

```rust
use microsoft::{expiry, AuthError, Endpoints, Grant};
use reqwest::Client;
use serde_json::Value;

/// addMicrosoftAccount: o código da janela de login vira uma conta nova.
pub async fn login(client: &Client, ep: &Endpoints, code: &str, now_ms: i64) -> Result<NewAccount, AuthError> {
    let ms = microsoft::ms_token(client, ep, Grant::Code(code)).await?;
    let mc = microsoft::minecraft(client, ep, &ms.access_token).await?;
    Ok(NewAccount {
        uuid: mc.id,
        name: mc.name,
        tokens: MicrosoftTokens {
            mc_access: mc.access_token,
            mc_expires_at: expiry(now_ms, mc.expires_in),
            ms_access: ms.access_token,
            ms_refresh: ms.refresh_token,
            ms_expires_at: expiry(now_ms, ms.expires_in),
        },
    })
}

#[derive(Debug, PartialEq)]
pub enum Validation {
    Valid,
    /// Sessão renovada: gravar com `Config::update_microsoft_account`.
    Refreshed(MicrosoftTokens),
    /// A Microsoft recusou: o jogador precisa entrar de novo. A conta não é apagada.
    Expired,
}

/// authmanager.js validateSelected. Só a Microsoft recusando derruba a sessão; sem rede a conta continua valendo.
pub async fn validate(client: &Client, ep: &Endpoints, account: &Value, now_ms: i64) -> Validation {
    // shortcut: conta Mojang (legado morto da 5.x) conta como válida; o servidor da Mojang não existe mais.
    if account["type"] != "microsoft" {
        return Validation::Valid;
    }
    // Comparações com data ausente são falsas no JS: sem `expiresAt` a sessão não venceu.
    let now = now_ms as f64;
    if !account["expiresAt"].as_f64().is_some_and(|e| now >= e) {
        return Validation::Valid;
    }
    let ms = &account["microsoft"];
    let ms_expired = ms["expires_at"].as_f64().is_some_and(|e| now >= e);
    let result: Result<MicrosoftTokens, AuthError> = async {
        let (ms_access, ms_refresh, ms_expires_at) = if ms_expired {
            let t = microsoft::ms_token(client, ep, Grant::Refresh(ms["refresh_token"].as_str().unwrap_or_default())).await?;
            (t.access_token, t.refresh_token, expiry(now_ms, t.expires_in))
        } else {
            let s = |k: &str| ms[k].as_str().unwrap_or_default().to_string();
            (s("access_token"), s("refresh_token"), ms["expires_at"].as_i64().unwrap_or_default())
        };
        let mc = microsoft::minecraft(client, ep, &ms_access).await?;
        Ok(MicrosoftTokens { mc_access: mc.access_token, mc_expires_at: expiry(now_ms, mc.expires_in), ms_access, ms_refresh, ms_expires_at })
    }
    .await;
    match result {
        Ok(t) => Validation::Refreshed(t),
        Err(e) if e.rejected() => Validation::Expired,
        Err(_) => Validation::Valid,
    }
}
```

- [ ] **Step 4: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core auth::`
Expected: 16 passed (8 de `auth::tests`, 8 de `auth::microsoft::tests`).

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/auth/mod.rs
git commit -m "feat(core): login e renovação da sessão como no authmanager" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Janelas de login e logout da Microsoft

**Files:**
- Create: `src-tauri/src/msft.rs`
- Modify: `src-tauri/src/main.rs` (`mod msft;`)
- Modify: `src-tauri/Cargo.toml` (tokio)

Não há teste automático nesta task: as janelas dependem do webview. A conferência é na Task 7.

- [ ] **Step 1: tokio no src-tauri**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe add -p oblyvium-launcher tokio@1 --features sync,time`
Expected: `tokio = { version = "1", features = ["sync", "time"] }` em `src-tauri/Cargo.toml` (a mesma versão que o Tauri já usa no `Cargo.lock`).

- [ ] **Step 2: Implementação**

Criar `src-tauri/src/msft.rs`:

```rust
//! Janelas da Microsoft (index.js da 5.x). O login devolve a query da página de retorno; o logout só existe para a
//! Microsoft limpar os cookies dela, que ficam no mesmo armazenamento do webview do launcher.
//! As janelas carregam páginas de fora e não têm acesso aos comandos: capabilities/default.json só lista "main".

use launcher_core::auth::microsoft::{login_url, LOGOUT_DONE, LOGOUT_URL, REDIRECT_URI};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::window::Color;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::oneshot;

const LOGIN: &str = "msft-login";
const LOGOUT: &str = "msft-logout";
const BACKGROUND: Color = Color(34, 34, 34, 255);

pub enum Login {
    /// Query da página de retorno: `code`, ou `error` e `error_description`.
    Query(HashMap<String, String>),
    /// O jogador fechou a janela antes de terminar.
    NotFinished,
    AlreadyOpen,
}

pub enum Logout {
    Done,
    NotFinished,
    AlreadyOpen,
}

/// Resposta que sai uma vez só: quem chegar primeiro (página de retorno ou janela fechada) vence.
struct Reply<T>(Mutex<Option<oneshot::Sender<T>>>);

impl<T> Reply<T> {
    fn new() -> (Arc<Self>, oneshot::Receiver<T>) {
        let (tx, rx) = oneshot::channel();
        (Arc::new(Reply(Mutex::new(Some(tx)))), rx)
    }

    fn send(&self, v: T) {
        if let Some(tx) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = tx.send(v);
        }
    }
}

/// Fecha fora do aviso de navegação: fechar de dentro dele pode travar o webview.
fn close(app: &AppHandle, label: &'static str) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.close();
        }
    });
}

fn external(url: &str) -> Result<WebviewUrl, String> {
    Ok(WebviewUrl::External(url.parse().map_err(|e| format!("endereço inválido: {e}"))?))
}

pub async fn login(app: &AppHandle) -> Result<Login, String> {
    if app.get_webview_window(LOGIN).is_some() {
        return Ok(Login::AlreadyOpen);
    }
    let (reply, rx) = Reply::new();
    let prefix = format!("{REDIRECT_URI}?");
    // Vale para o aviso de navegação e para o fim do carregamento: o primeiro que vir o retorno responde.
    let check = {
        let (reply, app) = (reply.clone(), app.clone());
        Arc::new(move |url: &Url| -> bool {
            if !url.as_str().starts_with(&prefix) {
                return true;
            }
            reply.send(Login::Query(url.query_pairs().into_owned().collect()));
            close(&app, LOGIN);
            false
        })
    };
    let (nav, load) = (check.clone(), check);
    let win = WebviewWindowBuilder::new(app, LOGIN, external(&login_url())?)
        .title("Login Microsoft")
        .inner_size(520.0, 600.0)
        .background_color(BACKGROUND)
        .on_navigation(move |url| nav(url))
        .on_page_load(move |_, payload| {
            load(payload.url());
        })
        .build()
        .map_err(|e| e.to_string())?;
    let closed = reply.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            closed.send(Login::NotFinished);
        }
    });
    rx.await.map_err(|e| e.to_string())
}

pub async fn logout(app: &AppHandle) -> Result<Logout, String> {
    if app.get_webview_window(LOGOUT).is_some() {
        return Ok(Logout::AlreadyOpen);
    }
    let (reply, rx) = Reply::new();
    let done = Arc::new(AtomicBool::new(false));
    let check = {
        let (reply, app, done) = (reply.clone(), app.clone(), done.clone());
        Arc::new(move |url: &Url| {
            if url.as_str().starts_with(LOGOUT_DONE) && !done.swap(true, Ordering::SeqCst) {
                let (reply, app) = (reply.clone(), app.clone());
                // Como a 5.x: 5 s para a Microsoft terminar de limpar a sessão antes de fechar.
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    reply.send(Logout::Done);
                    close(&app, LOGOUT);
                });
            }
        })
    };
    let (nav, load) = (check.clone(), check);
    let win = WebviewWindowBuilder::new(app, LOGOUT, external(LOGOUT_URL)?)
        .title("Logout Microsoft")
        .inner_size(520.0, 600.0)
        .background_color(BACKGROUND)
        .on_navigation(move |url| {
            nav(url);
            true
        })
        .on_page_load(move |_, payload| load(payload.url()))
        .build()
        .map_err(|e| e.to_string())?;
    let closed = reply.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            // Fechou depois de sair: conta como saída, como na 5.x.
            closed.send(if done.load(Ordering::SeqCst) { Logout::Done } else { Logout::NotFinished });
        }
    });
    rx.await.map_err(|e| e.to_string())
}
```

Em `src-tauri/src/main.rs`, adicionar `mod msft;` entre `mod commands;` e `mod tray;`.

- [ ] **Step 3: Compilar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings`
Expected: sem erro. Avisos de `dead_code` em `msft` somem na Task 5, que usa as funções; se o clippy recusar por eles, adicionar temporariamente `#[allow(dead_code)]` acima de `mod msft;` e tirar na Task 5.

Se a assinatura de `on_navigation` ou `on_page_load` não bater com a do Tauri instalado (ver `~/.cargo/registry/src/*/tauri-2.*/src/webview/webview_window.rs`), ajustar só a forma de chamar, mantendo o comportamento: retorno capturado nos dois avisos, `false` no aviso de navegação do login para não abrir a página de retorno.

- [ ] **Step 4: Commit**

```bash
git add Cargo.lock src-tauri/Cargo.toml src-tauri/src/msft.rs src-tauri/src/main.rs
git commit -m "feat(tauri): janelas de login e logout da Microsoft" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Comandos de conta

**Files:**
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/main.rs`

- [ ] **Step 1: Retrato com contas**

Em `src-tauri/src/commands.rs`, nos `use` do topo, adicionar:

```rust
use crate::msft;
use launcher_core::auth::{self, microsoft};
use launcher_core::config::accounts::{AccountInfo, AccountsView};
use launcher_core::distro::view::strip_tags;
use std::time::{SystemTime, UNIX_EPOCH};
```

Na `struct Snapshot`, depois de `maximized: bool,`, adicionar `accounts: AccountsView,`. Em `boot_snapshot`, trocar `first_launch: state.first_launch,` por:

```rust
        // electron.ts boot: sem conta nenhuma também abre o primeiro acesso.
        first_launch: state.first_launch || !c.has_accounts(),
```

e, depois de `maximized: c.maximized(),`, adicionar `accounts: c.accounts(),`.

- [ ] **Step 2: Comandos**

No fim de `src-tauri/src/commands.rs`:

```rust
/// Erro com título para a tela (UserError do lado da interface).
#[derive(Serialize, Debug)]
pub struct UserErr {
    title: String,
    message: String,
}

impl UserErr {
    fn new(title: &str, message: impl Into<String>) -> Self {
        UserErr { title: title.into(), message: message.into() }
    }
}

impl From<microsoft::AuthError> for UserErr {
    fn from(e: microsoft::AuthError) -> Self {
        UserErr::new(e.title(), e.description())
    }
}

/// A conta que entrou e a lista já com ela.
#[derive(Serialize)]
pub struct LoginReply {
    account: AccountInfo,
    accounts: AccountsView,
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default()
}

/// electron.ts loginOffline: /^[a-zA-Z0-9_]{3,16}$/.
fn valid_offline_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[tauri::command(async)]
pub fn select_account(state: State<'_, AppState>, id: String) -> Result<AccountsView, String> {
    let c = update(&state, |c| {
        c.select_account(&id);
        Ok(())
    })?;
    Ok(c.accounts())
}

/// electron.ts validateSelectedAccount: sem conta selecionada, ou em qualquer erro, a conta vale.
#[tauri::command]
pub async fn validate_selected_account(state: State<'_, AppState>) -> Result<bool, String> {
    let Some(account) = lock(&state).selected_account().cloned() else {
        return Ok(true);
    };
    let Ok(client) = microsoft::client() else {
        return Ok(true);
    };
    Ok(match auth::validate(&client, &microsoft::Endpoints::live(), &account, now_ms()).await {
        auth::Validation::Valid => true,
        auth::Validation::Expired => false,
        auth::Validation::Refreshed(t) => {
            let uuid = account["uuid"].as_str().unwrap_or_default();
            // Na 5.x a falha ao gravar também cai no "vale": a sessão nova só não fica para a próxima abertura.
            if let Err(e) = update(&state, |c| {
                c.update_microsoft_account(uuid, &t);
                Ok(())
            }) {
                eprintln!("[contas] não gravou a sessão renovada: {e}");
            }
            true
        }
    })
}

#[tauri::command(async)]
pub fn login_offline(state: State<'_, AppState>, name: String) -> Result<LoginReply, UserErr> {
    if !valid_offline_name(&name) {
        return Err(UserErr::new("Nome inválido", "Use de 3 a 16 letras, números ou _."));
    }
    let mut account = None;
    let c = update(&state, |c| {
        account = Some(c.add_offline_account(&name));
        Ok(())
    })
    .map_err(|e| UserErr::new("Não foi possível criar a conta", e))?;
    Ok(LoginReply { account: account.expect("conta criada"), accounts: c.accounts() })
}

/// electron.ts loginMicrosoft: `None` quando o jogador fechou a janela ou recusou o acesso.
#[tauri::command]
pub async fn login_microsoft(app: AppHandle, state: State<'_, AppState>) -> Result<Option<LoginReply>, UserErr> {
    const FAILED: &str = "Não foi possível entrar com a Microsoft";
    let query = match msft::login(&app).await.map_err(|e| UserErr::new(FAILED, e))? {
        msft::Login::NotFinished => return Ok(None),
        msft::Login::AlreadyOpen => {
            return Err(UserErr::new("Login já aberto", "A janela de login da Microsoft já está aberta."))
        }
        msft::Login::Query(q) => q,
    };
    if let Some(error) = query.get("error") {
        if error == "access_denied" {
            return Ok(None);
        }
        let text = query.get("error_description").unwrap_or(error);
        return Err(UserErr::new("Erro no login da Microsoft", strip_tags(text)));
    }
    let code = query.get("code").map(String::as_str).unwrap_or_default();
    let new = auth::login(&microsoft::client()?, &microsoft::Endpoints::live(), code, now_ms()).await?;
    let mut account = None;
    let c = update(&state, |c| {
        account = Some(c.add_microsoft_account(&new));
        Ok(())
    })
    .map_err(|e| UserErr::new(FAILED, e))?;
    Ok(Some(LoginReply { account: account.expect("conta criada"), accounts: c.accounts() }))
}

/// electron.ts logout: `None` quando o jogador fechou a janela da Microsoft antes de sair; a conta fica.
#[tauri::command]
pub async fn logout(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Option<AccountsView>, UserErr> {
    const FAILED: &str = "Não foi possível sair da conta";
    let kind = {
        let c = lock(&state);
        match c.account(&id) {
            None => return Ok(Some(c.accounts())),
            Some(a) => a["type"].as_str().unwrap_or_default().to_string(),
        }
    };
    if kind == "microsoft" {
        match msft::logout(&app).await.map_err(|e| UserErr::new(FAILED, e))? {
            msft::Logout::Done => {}
            msft::Logout::NotFinished => return Ok(None),
            msft::Logout::AlreadyOpen => {
                return Err(UserErr::new("Logout já aberto", "A janela de logout da Microsoft já está aberta."))
            }
        }
    }
    // shortcut: conta Mojang (legado) sai sem invalidar o token no servidor da Mojang, que não existe mais.
    let c = update(&state, |c| {
        c.remove_account(&id);
        Ok(())
    })
    .map_err(|e| UserErr::new(FAILED, e))?;
    Ok(Some(c.accounts()))
}

#[cfg(test)]
mod tests {
    use super::valid_offline_name;

    #[test]
    fn offline_name_follows_the_5x_rule() {
        assert!(valid_offline_name("Steve_01"));
        assert!(valid_offline_name("abc"));
        assert!(!valid_offline_name("ab"));
        assert!(!valid_offline_name("a234567890123456X"));
        assert!(!valid_offline_name("com espaço"));
        assert!(!valid_offline_name("çedilha"));
    }
}
```

- [ ] **Step 3: Registrar**

Em `src-tauri/src/main.rs`, dentro do `generate_handler!`, depois de `commands::set_pack_mod_enabled,`:

```rust
            commands::select_account,
            commands::validate_selected_account,
            commands::login_offline,
            commands::login_microsoft,
            commands::logout,
```

Se a Task 4 deixou `#[allow(dead_code)]` acima de `mod msft;`, tirar agora.

- [ ] **Step 4: Testes e lint**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test --workspace` e depois `/c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings`
Expected: tudo passa (inclui `offline_name_follows_the_5x_rule`), sem avisos.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands.rs src-tauri/src/main.rs
git commit -m "feat(tauri): comandos de conta" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Interface em Tauri

**Files:**
- Modify: `ui/src/backend/tauri.ts`

- [ ] **Step 1: Tipos e retrato**

Em `ui/src/backend/tauri.ts`:

1. Trocar o comentário do topo por:

```ts
// Backend do launcher em Tauri. Fase 2b: janela, configurações, servidores, perfis, mods do modpack e contas vêm
// do Rust; o resto ainda é a simulação (mock.ts) e é trocado método a método nas fases seguintes.
```

2. No `import type` de `./types`, adicionar `AccountInfo`.

3. Depois de `type Snapshot = {`… adicionar o campo `accounts: AccountsView` dentro dele, e antes de `type Snapshot` declarar:

```ts
/** Contas na ordem em que entraram e a selecionada (AccountsView do Rust). */
type AccountsView = { list: AccountInfo[]; selected: string | null }
type LoginReply = { account: AccountInfo; accounts: AccountsView }
```

4. Depois de `setAvailability`, adicionar:

```ts
/** Erro do Rust com título (UserErr) vira UserError; texto solto ganha o título do contexto. */
function toUserError(e: unknown, title: string): UserError {
  if (e && typeof e === 'object' && 'title' in e && 'message' in e) {
    return new UserError(String(e.title), String(e.message))
  }
  return new UserError(title, String(e))
}
```

- [ ] **Step 2: Métodos**

No objeto devolvido por `createTauriBackend`, depois de `profileSettings: …`, adicionar:

```ts
    accounts: () => snap.accounts.list,
    selectedAccountId: () => snap.accounts.selected,
    selectAccount(id) {
      const before = snap.accounts
      if (before.list.some((a) => a.id === id)) snap.accounts = { ...before, selected: id }
      enqueue(() => invoke<AccountsView>('select_account', { id })).then(
        (a) => { snap.accounts = a },
        (e) => {
          snap.accounts = before
          fail('select_account')(e)
        },
      )
    },
    async validateSelectedAccount() {
      // Na fila: valida a conta que acabou de ser escolhida, não a anterior.
      try {
        return await enqueue(() => invoke<boolean>('validate_selected_account'))
      } catch {
        return true
      }
    },
    async loginMicrosoft() {
      // Fora da fila: a janela da Microsoft pode ficar aberta por minutos.
      try {
        const r = await invoke<LoginReply | null>('login_microsoft')
        if (!r) return null
        snap.accounts = r.accounts
        return r.account
      } catch (e) {
        throw toUserError(e, 'Não foi possível entrar com a Microsoft')
      }
    },
    async loginOffline(name) {
      try {
        const r = await enqueue(() => invoke<LoginReply>('login_offline', { name }))
        snap.accounts = r.accounts
        return r.account
      } catch (e) {
        throw toUserError(e, 'Não foi possível criar a conta')
      }
    },
    async logout(id) {
      try {
        const a = await invoke<AccountsView | null>('logout', { id })
        if (!a) return false
        snap.accounts = a
        return true
      } catch (e) {
        throw toUserError(e, 'Não foi possível sair da conta')
      }
    },
```

- [ ] **Step 3: Build**

Run: `npm --prefix ui run build`
Expected: `tsc --noEmit`, a checagem do i18n e o `vite build` passam.

Conferir que cada `invoke` tem um comando registrado em `src-tauri/src/main.rs` com os mesmos nomes de argumento (`id`, `name`).

- [ ] **Step 4: Commit**

```bash
git add ui/src/backend/tauri.ts
git commit -m "feat(ui): contas do Tauri vindas do Rust" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Verificação

- [ ] **Step 1: Testes e lint**

Run: `cargo test --workspace`, depois `cargo clippy --workspace --all-targets -- -D warnings`, depois `npm --prefix ui run build`.
Expected: tudo passa, sem avisos.

- [ ] **Step 2: Retrato da pasta de dados antes**

Com a 5.x fechada, no PowerShell:

```powershell
Get-ChildItem "$env:APPDATA\.OblyviumLauncher" -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTime -Maximum | Select-Object Count, Maximum
```

Anote `Count` e `Maximum`.

- [ ] **Step 3: Conferência na janela (pelo jogador)**

Com uma pasta de config temporária (o `cargo` precisa estar no PATH do PowerShell para o `tauri dev`):

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"; $env:OBLYVIUM_CONFIG_DIR = "$env:TEMP\oblyvium-tauri-2b"; npx tauri dev
```

Lista para o jogador conferir:

1. Sem conta, o launcher abre no primeiro acesso.
2. Entrar com a Microsoft: abre a janela "Login Microsoft"; depois de entrar ela fecha sozinha e a conta aparece com o nome do Minecraft.
3. Abrir o login e fechar a janela sem entrar: nada muda e nenhum erro aparece.
4. Criar uma conta offline com nome válido; tentar um nome com espaço mostra "Nome inválido".
5. Trocar entre as duas contas; fechar e abrir: a escolhida continua.
6. Sair da conta Microsoft: abre "Logout Microsoft", fecha sozinha cerca de 5 s depois e a conta sai da lista. Entrar de novo mostra a escolha de conta da Microsoft.
7. Sair da conta offline: sai sem abrir janela.

- [ ] **Step 4: Retrato da pasta de dados depois**

Rode o mesmo comando do Step 2. Expected: `Count` e `Maximum` iguais aos anotados. Se mudaram, pare e reporte.

Apague a pasta temporária, que guarda tokens de verdade: `Remove-Item -Recurse -Force "$env:TEMP\oblyvium-tauri-2b"`.

- [ ] **Step 5: Registrar o resultado**

Em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`, adicionar no fim:

```markdown
## Fase 2b (contas)

- `cargo test --workspace`: <N> passaram; clippy sem avisos; build da interface sem erro.
- Conferência na janela: <resultado de cada item da lista da Task 7>.
- Pasta de dados: mesma contagem e mesma data de alteração antes e depois.
- Ficou para a fase das skins: token do Minecraft para trocar skin (`mcToken`).
- Contas Mojang (legado): continuam na lista, valem sem checar e saem sem chamar a Mojang.
```

```bash
git add docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md
git commit -m "docs: resultado da Fase 2b" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
