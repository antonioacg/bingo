//! O orquestrador de verdade, por WebSocket.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::{Message, client::IntoClientRequest}};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
const ROOM: &str = "0123456789abcdef0123456789abcdef";

async fn start() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    tokio::spawn(async move { bingo_server::listen(l, "../web".into()).await });
    addr
}
async fn next(ws: &mut Ws) -> Option<Value> {
    match timeout(Duration::from_secs(3), ws.next()).await.expect("sem resposta") {
        Some(Ok(Message::Text(t))) => serde_json::from_str(&t).ok(),
        _ => None,
    }
}
async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}
async fn open(addr: &str, room: &str, key: u8, signed_room: &str) -> (Ws, Option<Value>) {
    open_with(addr, room, key, signed_room, None).await
}
async fn open_with(addr: &str, room: &str, key: u8, signed_room: &str, header: Option<(&'static str, String)>) -> (Ws, Option<Value>) {
    // Pouco espaço para receber, para o teste de quem não lê.
    let tcp = tokio::net::TcpSocket::new_v4().unwrap();
    tcp.set_recv_buffer_size(16 * 1024).unwrap();
    let mut request = format!("ws://{addr}/room/{room}").into_client_request().unwrap();
    if let Some((k, v)) = header {
        request.headers_mut().insert(k, v.parse().unwrap());
    }
    let tcp = MaybeTlsStream::Plain(tcp.connect(addr.parse().unwrap()).await.unwrap());
    let (mut ws, _) = tokio_tungstenite::client_async(request, tcp).await.unwrap();
    let n = next(&mut ws).await.unwrap()["n"].as_str().unwrap().to_string();
    let sk = SigningKey::from_bytes(&[key; 32]);
    let sig = sk.sign(format!("bingo/relay\n{n}\n{signed_room}").as_bytes());
    send(&mut ws, json!({"t": "auth", "pk": B64.encode(sk.verifying_key().to_bytes()), "s": B64.encode(sig.to_bytes())})).await;
    let first = next(&mut ws).await;
    (ws, first)
}

#[tokio::test]
async fn presenca_e_entrega_so_ao_destinatario() {
    let addr = start().await;
    let (mut a, ready) = open(&addr, ROOM, 1, ROOM).await;
    assert_eq!(ready.unwrap(), json!({"t": "ready", "peers": []}));
    let (mut b, ready) = open(&addr, ROOM, 2, ROOM).await;
    let a_id = ready.unwrap()["peers"][0].as_str().unwrap().to_string();
    let b_id = next(&mut a).await.unwrap()["id"].as_str().unwrap().to_string();
    let (mut c, _) = open(&addr, ROOM, 3, ROOM).await;
    assert_eq!(next(&mut a).await.unwrap()["t"], "join");
    assert_eq!(next(&mut b).await.unwrap()["t"], "join");

    send(&mut a, json!({"t": "msg", "to": [b_id, b_id], "d": "cifrado"})).await;
    assert_eq!(next(&mut b).await.unwrap(), json!({"t": "msg", "from": a_id, "d": "cifrado"}));
    // Nem repetido para B, nem visto por C: o próximo de cada um já é outra coisa.
    for ws in [&mut b, &mut c] {
        send(ws, json!({"t": "ping"})).await;
        assert_eq!(next(ws).await.unwrap()["t"], "pong");
    }
    drop(b);
    assert_eq!(next(&mut a).await.unwrap(), json!({"t": "leave", "id": b_id}));
}

#[tokio::test]
async fn salas_sao_isoladas() {
    let addr = start().await;
    let other = "ffffffffffffffffffffffffffffffff";
    let (_a, _) = open(&addr, ROOM, 1, ROOM).await;
    let (_b, ready) = open(&addr, other, 2, other).await;
    assert_eq!(ready.unwrap()["peers"], json!([]));
}

#[tokio::test]
async fn sem_a_chave_nao_entra() {
    let addr = start().await;
    // Assinatura feita para outra sala.
    assert_eq!(open(&addr, ROOM, 1, "ffffffffffffffffffffffffffffffff").await.1, None);
    let (mut ws, _) = connect_async(format!("ws://{addr}/room/{ROOM}")).await.unwrap();
    next(&mut ws).await;
    send(&mut ws, json!({"t": "msg", "to": [], "d": "x"})).await;
    assert_eq!(next(&mut ws).await, None);
    assert!(connect_async(format!("ws://{addr}/room/curta")).await.is_err());
}

#[tokio::test]
async fn reconectar_substitui_a_conexao_velha() {
    let addr = start().await;
    let (mut old, _) = open(&addr, ROOM, 1, ROOM).await;
    let (mut b, ready) = open(&addr, ROOM, 2, ROOM).await;
    let a_id = ready.unwrap()["peers"][0].clone();
    next(&mut old).await;
    let (mut new, ready) = open(&addr, ROOM, 1, ROOM).await;
    assert_eq!(ready.unwrap()["peers"].as_array().unwrap().len(), 1);
    assert_eq!(next(&mut b).await.unwrap()["t"], "join");
    // A velha não fala mais, e a saída dela não derruba a nova.
    let _ = old.send(Message::Text(json!({"t": "msg", "to": [a_id], "d": "x"}).to_string().into())).await;
    drop(old);
    send(&mut b, json!({"t": "msg", "to": [a_id], "d": "oi"})).await;
    assert_eq!(next(&mut new).await.unwrap()["d"], "oi");
}

#[tokio::test]
async fn quem_inunda_e_desligado() {
    let addr = start().await;
    let (mut a, _) = open(&addr, ROOM, 1, ROOM).await;
    for _ in 0..600 {
        if a.send(Message::Text(r#"{"t":"msg","to":[],"d":""}"#.into())).await.is_err() {
            break;
        }
    }
    assert_eq!(next(&mut a).await, None);
}

#[tokio::test]
async fn numero_leva_a_visita_so_ao_dono() {
    let addr = start().await;
    let (mut host, _) = open(&addr, ROOM, 1, ROOM).await;
    send(&mut host, json!({"t": "number", "want": "0042"})).await;
    assert_eq!(next(&mut host).await.unwrap()["n"], "0042");
    let other = "ffffffffffffffffffffffffffffffff";
    let (mut b, _) = open(&addr, other, 2, other).await;
    // Número ocupado: ganha outro.
    send(&mut b, json!({"t": "number", "want": "0042"})).await;
    assert_ne!(next(&mut b).await.unwrap()["n"], "0042");

    let (mut v, _) = connect_async(format!("ws://{addr}/number/0042")).await.unwrap();
    v.send(Message::Text("oi".into())).await.unwrap();
    let got = next(&mut host).await.unwrap();
    assert_eq!((&got["t"], &got["d"]), (&json!("visit"), &json!("oi")));
    // Outra sala não consegue responder à visita alheia.
    send(&mut b, json!({"t": "visit", "v": got["v"], "d": "\"falso\""})).await;
    send(&mut b, json!({"t": "ping"})).await;
    next(&mut b).await;
    send(&mut host, json!({"t": "visit", "v": got["v"], "d": "\"certo\""})).await;
    assert_eq!(next(&mut v).await.unwrap(), "certo");

    // Cheio: quem passa do limite é avisado para esperar, sem confundir com número errado.
    let mut waiting = vec![];
    for _ in 0..3 {
        waiting.push(connect_async(format!("ws://{addr}/number/0042")).await.unwrap().0);
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (mut late, _) = connect_async(format!("ws://{addr}/number/0042")).await.unwrap();
    assert_eq!(next(&mut late).await.unwrap()["t"], "busy");

    // O número some com o dono.
    drop(host);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (mut v, _) = connect_async(format!("ws://{addr}/number/0042")).await.unwrap();
    assert_eq!(next(&mut v).await.unwrap()["t"], "unknown");
}

#[tokio::test]
async fn pedido_que_nao_termina_e_desligado() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = start().await;
    let mut slow = TcpStream::connect(&addr).await.unwrap();
    slow.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").await.unwrap();
    let mut idle = TcpStream::connect(&addr).await.unwrap();
    idle.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
    for s in [&mut slow, &mut idle] {
        timeout(Duration::from_secs(13), s.read_to_end(&mut vec![])).await.expect("ainda aberta").ok();
    }
}

#[tokio::test]
async fn quem_nao_le_e_desligado_e_os_outros_seguem() {
    let addr = start().await;
    let (mut a, _) = open(&addr, ROOM, 1, ROOM).await;
    let (_stuck, _) = open(&addr, ROOM, 2, ROOM).await;
    let stuck_id = next(&mut a).await.unwrap()["id"].as_str().unwrap().to_string();
    let (mut c, _) = open(&addr, ROOM, 3, ROOM).await;
    let c_id = next(&mut a).await.unwrap()["id"].as_str().unwrap().to_string();
    let big = "x".repeat(60_000);
    for i in 0..200 {
        send(&mut a, json!({"t": "msg", "to": [stuck_id], "d": big})).await;
        if i % 50 == 0 {
            send(&mut a, json!({"t": "msg", "to": [c_id], "d": "oi"})).await;
            assert_eq!(next(&mut c).await.unwrap()["d"], "oi");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let left = timeout(Duration::from_secs(14), async {
        loop {
            send(&mut a, json!({"t": "ping"})).await;
            if next(&mut a).await.unwrap() == json!({"t": "leave", "id": stuck_id}) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
    left.await.expect("a conexão parada continuou na sala");
}

#[tokio::test]
async fn conexao_acaba_no_prazo_do_passe() {
    let addr = start().await;
    let clock = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let pass = |exp: u64| format!("e30.{}.x", B64.encode(json!({"aud": "bingo", "exp": exp}).to_string()));
    let (mut host, _) = open(&addr, ROOM, 1, ROOM).await;
    for (key, name, start) in [(2, "authorization", "Bearer "), (3, "cookie", "a=b; bingo_guest=")] {
        let now = clock();
        let (_ws, ready) = open_with(&addr, ROOM, key, ROOM, Some((name, format!("{start}{}", pass(now + 3))))).await;
        assert_eq!(ready.unwrap()["t"], "ready");
        let id = next(&mut host).await.unwrap()["id"].clone();
        std::mem::forget(_ws);
        // Só ela cai; o anfitrião, sem passe, continua.
        let left = timeout(Duration::from_secs(5), next(&mut host)).await;
        assert_eq!(left.unwrap().unwrap(), json!({"t": "leave", "id": id}));
        assert!(clock() >= now + 2);
    }
    // Vencido: nem entra, pela sala ou pelo número.
    for path in [format!("room/{ROOM}"), "number/1234".into()] {
        let mut request = format!("ws://{addr}/{path}").into_client_request().unwrap();
        request.headers_mut().insert("authorization", format!("Bearer {}", pass(clock() - 1)).parse().unwrap());
        let refused = connect_async(request).await.unwrap_err().to_string();
        assert!(refused.contains("401"), "{path}: {refused}");
    }
    // Sem sentido: não derruba quem vem sem passe.
    for bad in ["Bearer x", "Bearer a.b.c", "Bearer"] {
        let (_, ready) = open_with(&addr, ROOM, 4, ROOM, Some(("authorization", bad.into()))).await;
        assert_eq!(ready.unwrap()["t"], "ready");
    }
}
