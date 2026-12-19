//! Janelas da Microsoft (index.js da 5.x). O login devolve a query da página de retorno; o logout só existe para a
//! Microsoft limpar os cookies dela, que ficam no mesmo armazenamento do webview do launcher.
//! As janelas carregam páginas de fora e não têm acesso aos comandos: capabilities/default.json só lista "main".

use launcher_core::auth::microsoft::{LOGOUT_DONE, LOGOUT_URL, REDIRECT_URI};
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
        let tx = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(tx) = tx {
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

pub async fn login(app: &AppHandle, url: &str) -> Result<Login, String> {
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
    let win = WebviewWindowBuilder::new(app, LOGIN, external(url)?)
        .title("Login Microsoft")
        .inner_size(520.0, 600.0)
        .background_color(BACKGROUND)
        .on_navigation(move |url| nav(url))
        .on_page_load(move |_, payload| {
            load(payload.url());
        })
        .build();
    // Dois cliques seguidos passam os dois pela checagem acima; o segundo bate no rótulo repetido.
    let win = match win {
        Ok(w) => w,
        Err(_) if app.get_webview_window(LOGIN).is_some() => return Ok(Login::AlreadyOpen),
        Err(e) => return Err(e.to_string()),
    };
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
        .build();
    let win = match win {
        Ok(w) => w,
        Err(_) if app.get_webview_window(LOGOUT).is_some() => return Ok(Logout::AlreadyOpen),
        Err(e) => return Err(e.to_string()),
    };
    let closed = reply.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            // Fechou depois de sair: conta como saída, como na 5.x.
            closed.send(if done.load(Ordering::SeqCst) { Logout::Done } else { Logout::NotFinished });
        }
    });
    rx.await.map_err(|e| e.to_string())
}
