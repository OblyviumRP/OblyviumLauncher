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

/// Uma rota do servidor de teste, com cabeçalhos extras.
pub struct Route {
    path: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Route {
    pub fn new(path: &str, status: u16, body: &str) -> Self {
        Route { path: path.into(), status, headers: Vec::new(), body: body.into() }
    }

    #[allow(dead_code)] // usado a partir das tasks de notificações e changelog
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// `routes`: caminho sem query → (status, corpo JSON). Caminho sem rota responde 404 com corpo vazio.
pub fn serve(routes: &[(&str, u16, &str)]) -> Server {
    serve_routes(routes.iter().map(|(p, s, b)| Route::new(p, *s, b)).collect())
}

/// Como `serve`, com cabeçalhos por rota. Nenhuma resposta leva `Date`; 304 vai sem corpo.
pub fn serve_routes(routes: Vec<Route>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: HashMap<String, Route> = routes.into_iter().map(|r| (r.path.clone(), r)).collect();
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
            log.lock().unwrap().push(Request { path: path.clone(), headers, body: String::from_utf8_lossy(&body).into() });
            let (status, extra, resp) = match routes.get(&path) {
                Some(r) => (r.status, r.headers.clone(), r.body.clone()),
                None => (404, Vec::new(), String::new()),
            };
            let mut head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n");
            for (k, v) in extra {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            let _ = if status == 304 {
                write!(s, "{head}\r\n")
            } else {
                write!(s, "{head}Content-Length: {}\r\n\r\n{resp}", resp.len())
            };
        }
    });
    Server { base, requests }
}

/// Endereço onde ninguém escuta.
pub fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
