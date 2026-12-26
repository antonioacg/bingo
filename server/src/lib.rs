//! Orquestrador: salas, presença e relay, no espírito do DERP. Também entrega as páginas.
//!
//! Só vê endereços e blocos cifrados. Não conhece nomes, cartelas nem bolas, não decide nada do
//! jogo e não grava nada: uma sala existe enquanto houver alguém nela.
use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, State, WebSocketUpgrade, ws::{Message, WebSocket}},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::{Signature, VerifyingKey};
use futures_util::{SinkExt, StreamExt};
use hyper_util::{rt::{TokioIo, TokioTimer}, service::TowerToHyperService};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicU64, AtomicUsize, Ordering}}, time::{Duration, SystemTime}};
use tokio::{net::TcpListener, sync::{Semaphore, mpsc}, time::timeout};
use tower_http::{services::{ServeDir, ServeFile}, set_header::SetResponseHeaderLayer};

const MAX_FRAME: usize = 64 * 1024;
const MAX_PEERS: usize = 120;
const MAX_ROOMS: usize = 2_000;
const MAX_VISITORS: usize = 4;
const QUEUE: usize = 256;
/// Bytes à espera de um participante, e de todos juntos: quem não lê não pode encher a memória.
const MAX_WAITING: usize = 256 * 1024;
const MAX_WAITING_ALL: usize = 16 * 1024 * 1024;
const MAX_SOCKETS: usize = 1_000;
/// Com as que só pedem páginas. Sobra lugar para o /health mesmo com as salas cheias.
const MAX_CONNECTIONS: usize = 1_500;
/// Tempo para uma mensagem sair; depois disso a conexão está parada.
const STUCK: Duration = Duration::from_secs(10);
const FOREVER: Duration = Duration::from_secs(365 * 86_400);
const SILENT: Duration = Duration::from_secs(20);
/// Balde de fichas por conexão.
const PER_SECOND: f64 = 60.0;
const BURST: f64 = 240.0;

struct Peer {
    conn: u64,
    tx: Queue,
}

/// Bytes na fila; devolve a conta ao sair, de qualquer jeito que saia.
struct Queued {
    text: Arc<str>,
    mine: Arc<AtomicUsize>,
    all: Arc<AtomicUsize>,
}
impl Drop for Queued {
    fn drop(&mut self) {
        self.mine.fetch_sub(self.text.len(), Ordering::Relaxed);
        self.all.fetch_sub(self.text.len(), Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Queue {
    tx: mpsc::Sender<Queued>,
    mine: Arc<AtomicUsize>,
    all: Arc<AtomicUsize>,
}
impl Queue {
    /// Sem lugar, a mensagem se perde: o motor percebe a lacuna e pede de novo.
    fn push(&self, text: Arc<str>) -> bool {
        let n = text.len();
        let mine = self.mine.fetch_add(n, Ordering::Relaxed) + n;
        let all = self.all.fetch_add(n, Ordering::Relaxed) + n;
        let q = Queued { text, mine: self.mine.clone(), all: self.all.clone() };
        mine <= MAX_WAITING && all <= MAX_WAITING_ALL && self.tx.try_send(q).is_ok()
    }
}
#[derive(Default)]
struct Lobby {
    rooms: HashMap<String, HashMap<String, Peer>>,
    /// Números de sala: 4 dígitos e o participante (sala, endereço, conexão) que atende por eles.
    numbers: HashMap<String, (String, String, u64)>,
    /// Quem digitou um número e espera o anfitrião responder, com o número que chamou.
    visitors: HashMap<String, (String, mpsc::Sender<Arc<str>>)>,
    waiting: Arc<AtomicUsize>,
}
type Rooms = Arc<Mutex<Lobby>>;

static CONN: AtomicU64 = AtomicU64::new(1);
static SOCKETS: Semaphore = Semaphore::const_new(MAX_SOCKETS);

/// Como `axum::serve`, mas desliga quem não termina de pedir e limita as conexões abertas.
pub async fn listen(listener: TcpListener, web: PathBuf) -> std::io::Result<()> {
    let app = app(web);
    let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let place = places.clone().acquire_owned().await.unwrap();
        let Ok((io, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let _ = io.set_nodelay(true);
        let app = TowerToHyperService::new(app.clone());
        tokio::spawn(async move {
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(TokioTimer::new()).header_read_timeout(STUCK);
            let _ = http.serve_connection(TokioIo::new(io), app).with_upgrades().await;
            drop(place);
        });
    }
}

fn app(web: PathBuf) -> Router {
    // Sem scripts de fora, e o link da sala nunca vai em cabeçalhos. A página da TV precisa da biblioteca do Cast.
    let csp = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' https://www.gstatic.com; style-src 'self' 'unsafe-inline'; \
               img-src 'self' data: blob:; connect-src 'self' ws: wss: https:; frame-ancestors 'none'; base-uri 'none'";
    let set = |k: HeaderName, v: &'static str| SetResponseHeaderLayer::overriding(k, HeaderValue::from_static(v));
    Router::new()
        .route("/room/{id}", get(room))
        .route("/number/{n}", get(visit))
        .route("/health", get(|| async { "ok" }))
        .route("/sw.js", get(([(header::CONTENT_TYPE, "text/javascript")], worker(&web))))
        .route_service("/tv", ServeFile::new(web.join("tv.html")))
        .fallback_service(ServeDir::new(web))
        .layer(set(header::CONTENT_SECURITY_POLICY, csp))
        .layer(set(header::REFERRER_POLICY, "no-referrer"))
        .layer(set(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(set(header::CACHE_CONTROL, "no-cache"))
        .layer(DefaultBodyLimit::max(1024))
        .with_state(Rooms::default())
}

/// O service worker com a lista do que guardar e uma versão que muda com qualquer arquivo.
fn worker(web: &std::path::Path) -> String {
    let (mut files, mut hash) = (vec![], Sha256::new());
    for dir in ["", "voice/"] {
        for f in std::fs::read_dir(web.join(dir)).into_iter().flatten().flatten() {
            let name = format!("{dir}{}", f.file_name().to_string_lossy());
            if f.path().is_file() && !name.starts_with('.') {
                files.push(name);
            }
        }
    }
    files.sort();
    for f in &files {
        hash = hash.chain_update(f).chain_update(std::fs::read(web.join(f)).unwrap_or_default());
    }
    files.retain(|f| !["tv.html", "tv.js", "tv.mp4", "sw.js"].contains(&f.as_str()));
    // A página inicial é pedida pela pasta, não pelo nome do arquivo.
    files.iter_mut().filter(|f| *f == "index.html").for_each(|f| *f = "./".into());
    let code = std::fs::read_to_string(web.join("sw.js")).unwrap_or_default();
    format!("const VERSION = \"{}\";\nconst FILES = {};\n{code}", &B64.encode(hash.finalize())[..16], json!(files))
}

/// Quanto falta para vencer o passe com que esta conexão entrou, ou muito tempo se não há passe.
///
/// Quem confere a assinatura é a entrada, antes daqui. Aqui o prazo só serve para encerrar a
/// conexão que já estava aberta quando ele acaba e recusar as seguintes, já que a entrada tolera
/// um minuto de atraso. Mentir nele não dá nada a ninguém.
fn time_left(headers: &HeaderMap) -> Duration {
    let get = |k| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let cookie = get(header::COOKIE).split(';').find_map(|c| c.trim().strip_prefix("bingo_guest="));
    let left = || {
        let pass = get(header::AUTHORIZATION).strip_prefix("Bearer ").or(cookie)?;
        let claims: Value = serde_json::from_slice(&B64.decode(pass.split('.').nth(1)?).ok()?).ok()?;
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?;
        Some(Duration::from_secs(claims["exp"].as_u64()?).saturating_sub(now))
    };
    left().unwrap_or(FOREVER).min(FOREVER)
}

async fn room(Path(id): Path<String>, State(rooms): State<Rooms>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let left = time_left(&headers);
    if left.is_zero() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(open) = SOCKETS.try_acquire() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
    ws.max_message_size(MAX_FRAME).read_buffer_size(4096).on_upgrade(move |s| async move {
        let _open = open;
        let _ = serve(s, id, rooms, left).await;
    })
}

/// Quem digitou o número da sala troca até duas mensagens com o anfitrião, sem entrar na sala.
async fn visit(Path(n): Path<String>, State(rooms): State<Rooms>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if time_left(&headers).is_zero() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(open) = SOCKETS.try_acquire() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
    ws.max_message_size(1024).read_buffer_size(1024).on_upgrade(move |mut ws| async move {
        let _open = open;
        let id = CONN.fetch_add(1, Ordering::Relaxed).to_string();
        let (tx, mut rx) = mpsc::channel(2);
        let refused = {
            let mut l = rooms.lock().unwrap();
            if !l.numbers.contains_key(&n) {
                Some(r#"{"t":"unknown"}"#)
            } else if l.visitors.values().filter(|v| v.0 == n).count() >= MAX_VISITORS {
                // A página espera um pouco e tenta de novo.
                Some(r#"{"t":"busy"}"#)
            } else {
                l.visitors.insert(id.clone(), (n.clone(), tx));
                None
            }
        };
        if let Some(why) = refused {
            let _ = ws.send(Message::Text(why.into())).await;
            return;
        }
        let _ = timeout(STUCK, async {
            for _ in 0..2 {
                let Some(Ok(Message::Text(d))) = ws.recv().await else { return };
                if !knock(&rooms, &n, &id, &d) {
                    return;
                }
                tokio::select! {
                    m = rx.recv() => {
                        let Some(m) = m else { return };
                        if ws.send(Message::Text(m.as_ref().into())).await.is_err() {
                            return;
                        }
                    }
                    m = ws.recv() => if m.is_none() { return },
                }
            }
        }).await;
        rooms.lock().unwrap().visitors.remove(&id);
    })
}

fn knock(rooms: &Rooms, n: &str, id: &str, d: &str) -> bool {
    let l = rooms.lock().unwrap();
    let Some((room, peer, _)) = l.numbers.get(n) else { return false };
    let text = json!({"t": "visit", "v": id, "d": d}).to_string();
    l.rooms.get(room).and_then(|r| r.get(peer)).is_some_and(|p| p.tx.push(text.into()))
}

/// Dá um número livre, de preferência o que o participante já tinha.
fn number(rooms: &Rooms, room: &str, me: &str, conn: u64, want: Option<&str>) -> Option<String> {
    let mut l = rooms.lock().unwrap();
    l.numbers.retain(|_, (r, p, _)| (r.as_str(), p.as_str()) != (room, me));
    if l.numbers.len() >= MAX_ROOMS {
        return None;
    }
    let good = |n: &&str| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()) && !l.numbers.contains_key(*n);
    let n = match want.filter(good) {
        Some(n) => n.to_string(),
        None => loop {
            let mut b = [0u8; 4];
            getrandom::fill(&mut b).ok()?;
            let n = format!("{:04}", u32::from_le_bytes(b) % 10_000);
            if !l.numbers.contains_key(&n) {
                break n;
            }
        },
    };
    l.numbers.insert(n.clone(), (room.into(), me.into(), conn));
    Some(n)
}

/// O endereço é o resumo da chave pública; a assinatura do desafio prova a posse dela.
fn authenticate(text: &str, nonce: &str, room: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["t"] != "auth" {
        return None;
    }
    let pk: [u8; 32] = B64.decode(v["pk"].as_str()?).ok()?.try_into().ok()?;
    let sig: [u8; 64] = B64.decode(v["s"].as_str()?).ok()?.try_into().ok()?;
    let text = format!("bingo/relay\n{nonce}\n{room}");
    VerifyingKey::from_bytes(&pk).ok()?.verify_strict(text.as_bytes(), &Signature::from_bytes(&sig)).ok()?;
    let h = Sha256::new().chain_update(b"bingo/peer").chain_update(pk).finalize();
    Some(h[..12].iter().map(|b| format!("{b:02x}")).collect())
}

async fn serve(ws: WebSocket, room: String, rooms: Rooms, left: Duration) -> Option<()> {
    let end = tokio::time::Instant::now() + left;
    let (mut sink, mut stream) = ws.split();
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).ok()?;
    let nonce = B64.encode(nonce);
    sink.send(Message::Text(json!({"t": "challenge", "n": nonce}).to_string().into())).await.ok()?;
    let Message::Text(first) = timeout(Duration::from_secs(10), stream.next()).await.ok()??.ok()? else { return None };
    let me = authenticate(&first, &nonce, &room)?;

    let conn = CONN.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel::<Queued>(QUEUE);
    let tx = Queue { tx, mine: Arc::default(), all: rooms.lock().unwrap().waiting.clone() };
    if !enter(&rooms, &room, &me, conn, tx.clone()) {
        return None;
    }
    let mut writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if !matches!(timeout(STUCK, sink.send(Message::Text(m.text.as_ref().into()))).await, Ok(Ok(()))) {
                return;
            }
        }
        let _ = sink.close().await;
    });

    let (mut tokens, mut last) = (BURST, tokio::time::Instant::now());
    loop {
        // Se a escrita parou, a conexão acabou, mesmo que ainda chegue algo.
        let m = tokio::select! {
            m = timeout(SILENT, stream.next()) => m,
            _ = &mut writer => break,
            _ = tokio::time::sleep_until(end) => break,
        };
        let Ok(Some(Ok(m))) = m else { break };
        let now = tokio::time::Instant::now();
        tokens = (tokens + (now - last).as_secs_f64() * PER_SECOND).min(BURST) - 1.0;
        last = now;
        if tokens < 0.0 {
            break;
        }
        match m {
            Message::Text(t) => {
                let Ok(v) = serde_json::from_str::<Value>(&t) else { break };
                match v["t"].as_str() {
                    Some("ping") => {
                        tx.push(r#"{"t":"pong"}"#.into());
                    }
                    Some("msg") => {
                        if !forward(&rooms, &room, &me, conn, &v) {
                            break;
                        }
                    }
                    Some("number") => {
                        if let Some(n) = number(&rooms, &room, &me, conn, v["want"].as_str()) {
                            tx.push(json!({"t": "number", "n": n}).to_string().into());
                        }
                    }
                    Some("visit") => {
                        let l = rooms.lock().unwrap();
                        // Só responde a visitas ao seu próprio número.
                        if let Some((n, to)) = v["v"].as_str().and_then(|id| l.visitors.get(id))
                            && l.numbers.get(n).is_some_and(|o| o.2 == conn)
                        {
                            let _ = to.try_send(v["d"].as_str().unwrap_or_default().into());
                        }
                    }
                    _ => {}
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    leave(&rooms, &room, &me, conn);
    drop(tx);
    if !writer.is_finished() && timeout(Duration::from_secs(2), &mut writer).await.is_err() {
        writer.abort();
    }
    Some(())
}

fn tell(peers: &HashMap<String, Peer>, except: &str, v: Value) {
    let text: Arc<str> = v.to_string().into();
    for (_, p) in peers.iter().filter(|(id, _)| *id != except) {
        p.tx.push(text.clone());
    }
}

fn enter(rooms: &Rooms, room: &str, me: &str, conn: u64, tx: Queue) -> bool {
    let rooms = &mut rooms.lock().unwrap().rooms;
    if !rooms.contains_key(room) && rooms.len() >= MAX_ROOMS {
        return false;
    }
    let peers = rooms.entry(room.into()).or_default();
    if !peers.contains_key(me) && peers.len() >= MAX_PEERS {
        return false;
    }
    let others: Vec<&String> = peers.keys().filter(|id| *id != me).collect();
    tx.push(json!({"t": "ready", "peers": others}).to_string().into());
    // A conexão nova do mesmo participante toma o lugar da antiga, cuja fila se fecha aqui.
    peers.insert(me.into(), Peer { conn, tx });
    tell(peers, me, json!({"t": "join", "id": me}));
    true
}

fn leave(rooms: &Rooms, room: &str, me: &str, conn: u64) {
    let mut lobby = rooms.lock().unwrap();
    lobby.numbers.retain(|_, n| n.2 != conn);
    let rooms = &mut lobby.rooms;
    let Some(peers) = rooms.get_mut(room) else { return };
    if peers.get(me).is_some_and(|p| p.conn == conn) {
        peers.remove(me);
        tell(peers, me, json!({"t": "leave", "id": me}));
    }
    if peers.is_empty() {
        rooms.remove(room);
    }
}

/// `false` se esta conexão já foi substituída por outra do mesmo participante.
fn forward(rooms: &Rooms, room: &str, me: &str, conn: u64, v: &Value) -> bool {
    let lobby = rooms.lock().unwrap();
    let Some(peers) = lobby.rooms.get(room) else { return false };
    if peers.get(me).is_none_or(|p| p.conn != conn) {
        return false;
    }
    let text: Arc<str> = json!({"t": "msg", "from": me, "d": v["d"].as_str().unwrap_or_default()}).to_string().into();
    let mut to: Vec<&str> = v["to"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).take(MAX_PEERS).collect();
    to.sort();
    to.dedup();
    for id in to {
        if let Some(p) = peers.get(id) {
            p.tx.push(text.clone());
        }
    }
    true
}
