//! Modpacks dos jogadores (a 5.x chama de instâncias): guardar, montar a versão pela meta da Modrinth, instalar e
//! montar o comando. Não confundir com `crate::instance`, as pastas de jogo dos servidores da distribuição.

pub mod args;
pub mod install;
pub mod meta;
pub mod mrpack;
pub mod store;
pub mod switch;
pub mod view;

#[cfg(test)]
mod golden;

use crate::launch::maven::{js_string, number};
use serde_json::Value;
use std::path::Path;

/// `String(v ?? '')` do JS.
pub fn text_or_empty(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else {
        js_string(v)
    }
}

/// `String(v)` dentro de um template do JS, com o ausente virando "undefined".
pub fn js_name(v: &Value) -> String {
    if v.is_null() {
        "undefined".into()
    } else {
        js_string(v)
    }
}

/// `Number(v)` do JS. Lista e objeto viram NaN (o JS converte `[5]` em 5; nenhum JSON da 5.x tem isso).
pub fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => number(s),
        _ => f64::NAN,
    }
}

pub fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}
