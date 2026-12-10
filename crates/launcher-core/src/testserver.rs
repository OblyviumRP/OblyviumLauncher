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
    body: Vec<u8>,
    ranges: bool,
    cut_first: Option<usize>,
}

impl Route {
    pub fn new(path: &str, status: u16, body: &str) -> Self {
        Route { path: path.into(), status, headers: Vec::new(), body: body.as_bytes().to_vec(), ranges: false, cut_first: None }
    }

    /// Rota com corpo binário (um zip, por exemplo).
    pub fn bytes(path: &str, status: u16, body: Vec<u8>) -> Self {
        Route { body, ..Route::new(path, status, "") }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Responde `Range: bytes=N-` com 206 (ou 416 se N passa do fim).
    pub fn ranges(mut self) -> Self {
        self.ranges = true;
        self
    }

    /// No primeiro pedido, manda só `n` bytes do corpo (com o Content-Length inteiro) e fecha a conexão.
    pub fn cut_first(mut self, n: usize) -> Self {
        self.cut_first = Some(n);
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
        let mut hits: HashMap<String, usize> = HashMap::new();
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
            log.lock().unwrap().push(Request { path: path.clone(), headers: headers.clone(), body: String::from_utf8_lossy(&body).into() });
            let hit = hits.entry(path.clone()).or_insert(0);
            *hit += 1;
            let first = *hit == 1;
            let (mut status, mut extra, mut resp, ranges, cut) = match routes.get(&path) {
                Some(r) => (r.status, r.headers.clone(), r.body.clone(), r.ranges, r.cut_first),
                None => (404, Vec::new(), Vec::new(), false, None),
            };
            let from = headers
                .get("range")
                .and_then(|v| v.strip_prefix("bytes="))
                .and_then(|v| v.strip_suffix('-'))
                .and_then(|v| v.parse::<usize>().ok());
            if let (true, 200, Some(from)) = (ranges, status, from) {
                if from < resp.len() {
                    extra.push(("Content-Range".into(), format!("bytes {from}-{}/{}", resp.len() - 1, resp.len())));
                    resp = resp[from..].to_vec();
                    status = 206;
                } else {
                    resp = Vec::new();
                    status = 416;
                }
            }
            let mut head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n");
            for (k, v) in extra {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            if status == 304 {
                let _ = write!(s, "{head}\r\n");
            } else {
                let _ = write!(s, "{head}Content-Length: {}\r\n\r\n", resp.len());
                let send = match cut {
                    Some(n) if first => &resp[..n.min(resp.len())],
                    _ => &resp[..],
                };
                let _ = s.write_all(send);
            }
        }
    });
    Server { base, requests }
}

/// Endereço onde ninguém escuta.
pub fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
