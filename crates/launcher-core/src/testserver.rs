//! Servidor HTTP de teste em 127.0.0.1: responde por caminho (ou por uma função) e guarda os pedidos.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// Sem a query.
    pub path: String,
    /// O que vem depois do `?`, sem decodificar.
    pub query: String,
    /// Nomes em minúsculas.
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Request {
    /// Valor decodificado de um parâmetro da query.
    pub fn param(&self, name: &str) -> Option<String> {
        url::form_urlencoded::parse(self.query.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned())
    }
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

/// Resposta montada por `serve_fn`.
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Manda só estes bytes (com o Content-Length inteiro) e fecha: download cortado no meio.
    pub cut: Option<usize>,
}

impl Reply {
    pub fn json(status: u16, v: &serde_json::Value) -> Self {
        Reply { status, headers: Vec::new(), body: v.to_string().into_bytes(), cut: None }
    }

    pub fn bytes(status: u16, body: Vec<u8>) -> Self {
        Reply { status, headers: Vec::new(), body, cut: None }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn cut(mut self, n: usize) -> Self {
        self.cut = Some(n);
        self
    }
}

fn read_request(s: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(s);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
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
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Some(Request { method, path, query, headers, body: String::from_utf8_lossy(&body).into() })
}

fn write_reply(s: &mut TcpStream, r: &Reply) {
    let mut head = format!("HTTP/1.1 {} X\r\nContent-Type: application/json\r\nConnection: close\r\n", r.status);
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if r.status == 304 {
        let _ = write!(s, "{head}\r\n");
        return;
    }
    let _ = write!(s, "{head}Content-Length: {}\r\n\r\n", r.body.len());
    let _ = s.write_all(&r.body[..r.cut.unwrap_or(r.body.len()).min(r.body.len())]);
}

/// `routes`: caminho sem query → (status, corpo JSON). Caminho sem rota responde 404 com corpo vazio.
pub fn serve(routes: &[(&str, u16, &str)]) -> Server {
    serve_routes(routes.iter().map(|(p, s, b)| Route::new(p, *s, b)).collect())
}

/// Como `serve`, com cabeçalhos por rota. Nenhuma resposta leva `Date`; 304 vai sem corpo.
pub fn serve_routes(routes: Vec<Route>) -> Server {
    let routes: HashMap<String, Route> = routes.into_iter().map(|r| (r.path.clone(), r)).collect();
    let hits = Mutex::new(HashMap::<String, usize>::new());
    serve_fn(move |req| {
        let first = {
            let mut hits = hits.lock().unwrap();
            let hit = hits.entry(req.path.clone()).or_insert(0);
            *hit += 1;
            *hit == 1
        };
        let Some(r) = routes.get(&req.path) else { return Reply::bytes(404, Vec::new()) };
        let mut reply = Reply { status: r.status, headers: r.headers.clone(), body: r.body.clone(), cut: r.cut_first.filter(|_| first) };
        let from = req
            .headers
            .get("range")
            .and_then(|v| v.strip_prefix("bytes="))
            .and_then(|v| v.strip_suffix('-'))
            .and_then(|v| v.parse::<usize>().ok());
        if let (true, 200, Some(from)) = (r.ranges, r.status, from) {
            if from < reply.body.len() {
                reply.headers.push(("Content-Range".into(), format!("bytes {from}-{}/{}", reply.body.len() - 1, reply.body.len())));
                reply.body = reply.body[from..].to_vec();
                reply.status = 206;
            } else {
                reply.body = Vec::new();
                reply.status = 416;
            }
        }
        reply
    })
}

/// Cada pedido vira a resposta que a função montar (servidores falsos com lógica, como os de `test/helpers` da 5.x).
pub fn serve_fn(f: impl Fn(&Request) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let Some(req) = read_request(&s) else { continue };
            log.lock().unwrap().push(req.clone());
            write_reply(&mut s, &f(&req));
        }
    });
    Server { base, requests }
}

/// Endereço onde ninguém escuta.
pub fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
