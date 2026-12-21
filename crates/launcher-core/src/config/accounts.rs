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
