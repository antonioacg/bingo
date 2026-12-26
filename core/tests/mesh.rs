//! A mesh inteira em uma rede simulada: relay, conexões diretas, atraso, perda, repetição e quedas.
use bingo_core::engine::{Engine, In, Out, Role};
use bingo_core::rules::{Grid, Mode, Prize, completed_at};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

struct Node {
    e: Engine,
    /// Ligado ao relay.
    on: bool,
    /// App suspenso: nada roda e nada chega.
    asleep: bool,
    out: Vec<Out>,
}

struct Net {
    now: u64,
    rng: Rng,
    nodes: BTreeMap<String, Node>,
    queue: Vec<(u64, String, In)>,
    /// Sessões diretas abertas dos dois lados.
    direct_works: bool,
    signals: BTreeMap<u64, usize>,
    loss: u64,
    dup: u64,
    jitter: u64,
    relay_msgs: usize,
    relay_text: String,
    direct_msgs: usize,
    link: String,
}

fn op(v: Value) -> In {
    serde_json::from_value(v).unwrap()
}

impl Net {
    fn new(seed: u64) -> Net {
        let host = Engine::host([seed as u8; 32], "Ana", true, 1_000);
        let link = format!("https://bingo.test/#{}", host.fragment());
        let mut n = Net {
            now: 1_000, rng: Rng(seed + 99), nodes: BTreeMap::new(), queue: vec![], direct_works: false, signals: BTreeMap::new(),
            loss: 0, dup: 0, jitter: 20, relay_msgs: 0, relay_text: String::new(), direct_msgs: 0, link,
        };
        n.add("host", host);
        n
    }
    fn add(&mut self, name: &str, e: Engine) {
        self.nodes.insert(name.into(), Node { e, on: false, asleep: false, out: vec![] });
        self.connect(name);
    }
    fn guest(&mut self, name: &str, role: Role) {
        let mut seed = [0; 32];
        seed[..name.len()].copy_from_slice(name.as_bytes());
        let e = Engine::join(seed, &self.link, role, name, true, self.now).unwrap();
        self.add(name, e);
    }
    fn connect(&mut self, name: &str) {
        self.input(name, op(json!({"op": "relay_msg", "d": json!({"t": "challenge", "n": "abc"}).to_string()})));
        let peers: Vec<String> = self.nodes.values().filter(|n| n.on).map(|n| n.e.id.clone()).collect();
        let id = self.nodes[name].e.id.clone();
        self.nodes.get_mut(name).unwrap().on = true;
        for other in self.names() {
            if other != name && self.nodes[&other].on {
                self.input(&other, op(json!({"op": "relay_msg", "d": json!({"t": "join", "id": id}).to_string()})));
            }
        }
        self.input(name, op(json!({"op": "relay_msg", "d": json!({"t": "ready", "peers": peers}).to_string()})));
    }
    /// Cai do relay. `told` diz se o próprio aparelho percebeu.
    fn disconnect(&mut self, name: &str, told: bool) {
        self.nodes.get_mut(name).unwrap().on = false;
        let id = self.nodes[name].e.id.clone();
        if told {
            self.input(name, In::RelayDown);
        }
        for other in self.names() {
            if self.nodes[&other].on {
                self.input(&other, op(json!({"op": "relay_msg", "d": json!({"t": "leave", "id": id}).to_string()})));
            }
        }
    }
    fn names(&self) -> Vec<String> {
        self.nodes.keys().cloned().collect()
    }
    fn by_id(&self, id: &str) -> Option<String> {
        self.nodes.iter().find(|(_, n)| n.e.id == id).map(|(k, _)| k.clone())
    }

    fn input(&mut self, name: &str, input: In) {
        let node = self.nodes.get_mut(name).unwrap();
        if node.asleep {
            return;
        }
        let out = node.e.handle(self.now, input);
        for o in out {
            self.act(name, o);
        }
    }
    fn deliver(&mut self, to: &str, input: Value) {
        let copies = if self.rng.below(100) < self.dup { 2 } else { 1 };
        for _ in 0..copies {
            if self.rng.below(100) >= self.loss {
                let at = self.now + 5 + self.rng.below(self.jitter);
                self.queue.push((at, to.into(), op(input.clone())));
            }
        }
    }
    fn act(&mut self, name: &str, o: Out) {
        let me = self.nodes[name].e.id.clone();
        match o {
            Out::RelaySend { d } if self.nodes[name].on => {
                self.relay_text += &d;
                let v: Value = serde_json::from_str(&d).unwrap();
                if v["t"] == "ping" {
                    self.queue.push((self.now + 5, name.into(), op(json!({"op": "relay_msg", "d": r#"{"t":"pong"}"#}))));
                } else if v["t"] == "msg" {
                    self.relay_msgs += 1;
                    for to in v["to"].as_array().unwrap() {
                        let Some(to) = self.by_id(to.as_str().unwrap()) else { continue };
                        if self.nodes[&to].on {
                            self.deliver(&to, json!({"op": "relay_msg", "d": json!({"t": "msg", "from": me, "d": v["d"]}).to_string()}));
                        }
                    }
                }
            }
            Out::RtcStart { peer, sess, offer } => {
                if offer {
                    self.queue.push((self.now + 1, name.into(), op(json!({"op": "rtc_signal", "peer": peer, "sess": sess, "data": {"type": "offer"}}))));
                }
            }
            Out::RtcSignal { peer, sess, data } => {
                if data["type"] == "offer" {
                    self.queue.push((self.now + 1, name.into(), op(json!({"op": "rtc_signal", "peer": peer, "sess": sess, "data": {"type": "answer"}}))));
                }
                let n = self.signals.entry(sess).or_default();
                *n += 1;
                if *n >= 2 && self.direct_works {
                    let other = self.by_id(&peer).unwrap();
                    for (a, b) in [(name.to_string(), peer.clone()), (other, me.clone())] {
                        self.queue.push((self.now + 30, a, op(json!({"op": "rtc_open", "peer": b, "sess": sess}))));
                    }
                }
            }
            Out::RtcSend { peer, sess, d } if self.direct_works => {
                self.direct_msgs += 1;
                if let Some(to) = self.by_id(&peer) {
                    self.deliver(&to, json!({"op": "rtc_msg", "peer": me, "sess": sess, "d": d}));
                }
            }
            other => self.nodes.get_mut(name).unwrap().out.push(other),
        }
    }
    fn run(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += 10;
            let (due, rest) = std::mem::take(&mut self.queue).into_iter().partition(|q| q.0 <= self.now);
            self.queue = rest;
            for (_, to, input) in due as Vec<(u64, String, In)> {
                self.input(&to, input);
            }
            if self.now % 250 == 0 {
                for n in self.names() {
                    self.input(&n, In::Tick);
                }
            }
        }
    }
    fn cmd(&mut self, name: &str, v: Value) {
        self.input(name, op(v));
    }
    fn new_game(&mut self) {
        self.cmd("host", json!({"op": "new_game", "mode": "75", "auto": false, "interval": 5}));
    }
    /// Partida nova com o globo de verdade: as bolas são marcadas à mão.
    fn globe(&mut self) {
        self.cmd("host", json!({"op": "new_game", "mode": "75", "auto": false, "interval": 5, "globe": true}));
        self.run(500);
    }
    fn balls(&mut self, n: usize) {
        for _ in 0..n {
            self.cmd("host", json!({"op": "draw"}));
            self.run(300);
        }
    }
    fn same(&self, name: &str) -> bool {
        self.nodes[name].e.log.seq == self.nodes["host"].e.log.seq && self.nodes[name].e.state() == self.nodes["host"].e.state()
    }
    fn view(&self, name: &str) -> Value {
        self.nodes[name].e.view()
    }
    fn path(&self, name: &str) -> String {
        self.view(name)["host"]["path"].as_str().unwrap().into()
    }
}

fn party(seed: u64) -> Net {
    let mut n = Net::new(seed);
    n.guest("Bia", Role::Guest);
    n.guest("Caio", Role::Guest);
    n.guest("tv", Role::Tv);
    n.run(1_000);
    n.new_game();
    n.run(500);
    n
}

#[test]
fn partida_completa_so_pelo_relay() {
    let mut n = party(1);
    n.globe();
    assert_eq!(n.view("Bia")["cards"].as_array().unwrap().len(), 1);
    assert_ne!(n.view("Bia")["cards"], n.view("Caio")["cards"]);
    let card = n.view("Bia")["cards"][0].clone();
    let nums: Vec<u64> = card["grid"].as_array().unwrap().iter().map(|r| r[0].as_u64().unwrap()).collect();
    for (i, b) in nums.iter().enumerate() {
        if i == 4 {
            n.cmd("Bia", json!({"op": "claim", "code": card["code"]}));
            n.run(500);
            assert!(n.nodes["Bia"].out.iter().any(|o| matches!(o, Out::Notice { ok: false, text } if text.contains(&b.to_string()))));
        }
        n.cmd("host", json!({"op": "mark", "n": b}));
        n.run(100);
    }
    // Caio tenta usar a cartela da Bia.
    n.cmd("Caio", json!({"op": "claim", "code": card["code"]}));
    n.run(500);
    assert!(n.view("host")["game"]["prizes"][0]["winners"].as_array().unwrap().is_empty());
    n.cmd("Bia", json!({"op": "claim", "code": card["code"]}));
    n.run(500);
    for who in ["host", "Bia", "Caio", "tv"] {
        let v = n.view(who);
        assert_eq!(v["game"]["prizes"][0]["winners"][0]["name"], "Bia", "{who}");
        assert_eq!(v["game"]["paused"], true);
    }
    n.cmd("host", json!({"op": "pause", "on": false}));
    for b in 1..=75 {
        n.cmd("host", json!({"op": "mark", "n": b}));
        n.run(100);
    }
    assert_eq!(n.view("tv")["game"]["drawn"].as_array().unwrap().len(), 75);
    n.cmd("Bia", json!({"op": "claim", "code": card["code"]}));
    n.run(500);
    n.cmd("host", json!({"op": "end"}));
    n.run(500);
    assert_eq!(n.view("Caio")["game"]["prizes"][1]["winners"][0]["name"], "Bia");
    assert!(["Bia", "Caio", "tv"].iter().all(|x| n.same(x)));
    assert_eq!(n.direct_msgs, 0);
    // O relay não vê nomes, cartelas nem bolas.
    for secret in ["winners", "welcome", "events", "hello", card["code"].as_str().unwrap()] {
        assert!(!n.relay_text.contains(secret), "{secret} apareceu no relay");
    }
}

#[test]
fn rede_ruim_nao_corrompe_o_jogo() {
    for seed in 0..12 {
        let mut n = party(seed);
        n.direct_works = seed % 2 == 0;
        (n.loss, n.dup, n.jitter) = (25, 30, 1_500);
        n.balls(40);
        n.run(20_000);
        assert!(["Bia", "Caio", "tv"].iter().all(|x| n.same(x)), "semente {seed}");
        assert_eq!(n.view("Bia")["game"]["drawn"].as_array().unwrap().len(), 40);
    }
}

#[test]
fn migra_para_direta_e_volta_ao_relay() {
    let mut n = party(3);
    n.balls(3);
    assert_eq!(n.path("Bia"), "relay");
    n.direct_works = true;
    n.run(130_000);
    assert_eq!(n.path("Bia"), "direct");
    assert!(n.view("host")["people"].as_array().unwrap().iter().all(|p| p["link"]["path"] == "direct"));
    let before = n.relay_msgs;
    n.balls(10);
    assert!(n.same("Bia") && n.same("tv"));
    assert_eq!(n.relay_msgs, before, "com a direta de pé nada passa pelo relay");
    // A direta morre calada no meio do jogo.
    n.direct_works = false;
    n.balls(20);
    n.run(3_000);
    assert_eq!(n.path("Bia"), "relay");
    assert!(["Bia", "Caio", "tv"].iter().all(|x| n.same(x)));
    // E volta sozinha quando der.
    n.direct_works = true;
    n.run(130_000);
    assert_eq!(n.path("Bia"), "direct");
}

#[test]
fn queda_avisada_da_direta_volta_ao_relay_na_hora() {
    let mut n = party(4);
    n.direct_works = true;
    n.run(130_000);
    n.direct_works = false;
    for (a, b) in [("host", "Bia"), ("Bia", "host")] {
        let peer = n.nodes[b].e.id.clone();
        // A sessão é a mesma dos dois lados; um número errado é ignorado.
        n.cmd(a, json!({"op": "rtc_closed", "peer": peer, "sess": 1}));
        assert!(n.nodes[a].e.view().to_string().contains("direct"));
        for s in n.signals.keys().copied().collect::<Vec<_>>() {
            n.cmd(a, json!({"op": "rtc_closed", "peer": peer, "sess": s}));
        }
    }
    assert_eq!(n.path("Bia"), "relay");
    n.balls(1);
    assert!(n.same("Bia"));
}

#[test]
fn com_a_direta_o_jogo_segue_sem_o_orquestrador() {
    let mut n = party(5);
    n.direct_works = true;
    n.run(130_000);
    for who in ["host", "Bia", "Caio", "tv"] {
        n.disconnect(who, true);
    }
    n.balls(15);
    assert!(["Bia", "Caio", "tv"].iter().all(|x| n.same(x)));
    for who in ["host", "Bia", "Caio", "tv"] {
        n.connect(who);
    }
    n.balls(2);
    assert!(n.same("Bia"));
}

#[test]
fn quem_cai_volta_com_a_mesma_cartela_e_o_que_perdeu() {
    let mut n = party(6);
    n.balls(5);
    let cards = n.view("Bia")["cards"].clone();
    // Navegador fechado: só resta o que foi salvo.
    let saved = n.nodes["Bia"].e.save();
    n.disconnect("Bia", true);
    n.nodes.remove("Bia");
    n.balls(35);
    n.add("Bia", Engine::restore([42; 32], &saved, true, n.now).unwrap());
    n.run(2_000);
    assert!(n.same("Bia"));
    assert_eq!(n.view("Bia")["cards"], cards);
    assert_eq!(n.view("host")["people"].as_array().unwrap().len(), 3);
    // Chegar no meio do jogo traz o estado sem anunciar bolas antigas.
    n.guest("Duda", Role::Guest);
    n.run(2_000);
    assert!(n.same("Duda"));
    assert!(!n.nodes["Duda"].out.iter().any(|o| matches!(o, Out::Event { .. })));
}

#[test]
fn anfitriao_suspenso_volta_sem_atropelar_bolas() {
    let mut n = party(7);
    n.cmd("host", json!({"op": "auto", "on": true, "interval": 5}));
    n.run(21_000);
    let drawn = |n: &Net| n.view("host")["game"]["drawn"].as_array().unwrap().len();
    assert_eq!(drawn(&n), 4);
    n.nodes.get_mut("host").unwrap().asleep = true;
    n.disconnect("host", false);
    n.run(60_000);
    assert_eq!(n.path("Bia"), "off");
    // Enquanto isso, quem chega recebe o jogo de outro convidado.
    n.guest("Duda", Role::Guest);
    n.run(3_000);
    assert!(n.same("Duda"));
    n.nodes.get_mut("host").unwrap().asleep = false;
    n.input("host", In::RelayDown);
    n.connect("host");
    n.input("host", In::Wake);
    n.run(1_000);
    assert_eq!(drawn(&n), 4);
    n.run(5_000);
    assert_eq!(drawn(&n), 5);
    assert!(["Bia", "Caio", "Duda", "tv"].iter().all(|x| n.same(x)));
}

#[test]
fn app_fechado_reabre_a_mesma_sala_pausada() {
    let mut n = party(8);
    n.cmd("host", json!({"op": "auto", "on": true, "interval": 5}));
    n.run(11_000);
    let saved = n.nodes["host"].e.save();
    n.disconnect("host", true);
    n.nodes.remove("host");
    n.run(20_000);
    n.add("host", Engine::restore([43; 32], &saved, true, n.now).unwrap());
    n.run(8_000);
    assert_eq!(n.view("host")["game"]["paused"], true);
    assert_eq!(n.view("host")["people"].as_array().unwrap().iter().filter(|p| p["link"]["path"] == "relay").count(), 3);
    assert!(["Bia", "Caio", "tv"].iter().all(|x| n.same(x)));
    n.cmd("host", json!({"op": "pause", "on": false}));
    n.run(5_500);
    assert_eq!(n.view("tv")["game"]["drawn"].as_array().unwrap().len(), 3);
}

#[test]
fn bingo_pedido_com_perda_conta_uma_vez() {
    for seed in 0..10 {
        let mut n = party(seed + 20);
        n.globe();
        let card = n.view("Bia")["cards"][0].clone();
        for r in card["grid"].as_array().unwrap() {
            n.cmd("host", json!({"op": "mark", "n": r[0]}));
        }
        n.run(3_000);
        (n.loss, n.dup, n.jitter) = (40, 50, 1_000);
        n.cmd("Bia", json!({"op": "claim", "code": card["code"]}));
        n.run(40_000);
        let g = n.view("Bia")["game"].clone();
        assert_eq!(g["prizes"][0]["winners"].as_array().unwrap().len(), 1, "semente {seed}");
        assert_eq!(n.view("Bia")["claiming"], false);
        assert_eq!(n.nodes["Bia"].out.iter().filter(|o| matches!(o, Out::Notice { .. })).count(), 1);
    }
}

#[test]
fn cartela_impressa_e_conferida_pelo_anfitriao() {
    let mut n = party(9);
    n.globe();
    n.cmd("host", json!({"op": "print", "mode": "75", "count": 4}));
    let cards = n.nodes["host"].out.iter().find_map(|o| if let Out::Print { cards } = o { Some(cards.clone()) } else { None }).unwrap();
    assert_eq!(cards.len(), 4);
    assert!(!n.view("Bia").to_string().contains(&cards[0].code));
    n.cmd("host", json!({"op": "look", "code": cards[0].code}));
    assert!(n.nodes["host"].out.iter().any(|o| matches!(o, Out::Looked { check, .. } if !check.ok)));
    for r in &cards[0].grid {
        n.cmd("host", json!({"op": "mark", "n": r[0]}));
    }
    n.cmd("host", json!({"op": "award", "code": cards[0].code, "name": "Vovó"}));
    n.run(500);
    assert_eq!(n.view("tv")["game"]["prizes"][0]["winners"][0]["name"], "Vovó");
}

#[test]
fn convidado_nao_comanda_a_partida() {
    let mut n = party(10);
    let seq = n.nodes["host"].e.log.seq;
    for v in [json!({"op": "draw"}), json!({"op": "end"}), json!({"op": "mark", "n": 7}), json!({"op": "cards_per_player", "n": 6})] {
        n.cmd("Bia", v);
    }
    n.run(1_000);
    assert_eq!(n.nodes["host"].e.log.seq, seq);
    assert!(n.same("Bia"));
    // Sem o segredo da sala, nada do que se envia é aceito.
    let other = Engine::host([77; 32], "Zé", true, n.now);
    let link = format!("#{}", other.fragment());
    let mut z = Engine::join([78; 32], &link, Role::Guest, "Zé", true, n.now).unwrap();
    let host_id = n.nodes["host"].e.id.clone();
    z.handle(n.now, op(json!({"op": "relay_msg", "d": json!({"t": "ready", "peers": [host_id]}).to_string()})));
    assert_ne!(z.room_id(), n.nodes["host"].e.room_id());
}

#[test]
fn trocar_cartela_so_antes_da_primeira_bola() {
    let mut n = party(11);
    let a = n.view("Bia")["cards"].clone();
    n.cmd("Bia", json!({"op": "swap"}));
    n.run(300);
    let b = n.view("Bia")["cards"].clone();
    assert_ne!(a, b);
    n.balls(1);
    n.cmd("Bia", json!({"op": "swap"}));
    n.run(300);
    assert_eq!(n.view("Bia")["cards"], b);
    // Bingo de 90 troca o formato da cartela para todos.
    n.cmd("host", json!({"op": "new_game", "mode": "90", "auto": false, "interval": 5}));
    n.run(500);
    assert_eq!(n.view("Caio")["cards"][0]["grid"].as_array().unwrap().len(), 3);
}

#[test]
fn cartela_de_papel_fotografada_ganha_a_linha() {
    let mut n = party(12);
    n.globe();
    let passes: Value = serde_json::from_str(&std::fs::read_to_string("tests/photos/mesa-deitada.json").unwrap()).unwrap();
    n.cmd("host", json!({"op": "photo", "passes": passes}));
    let grid = n.nodes["host"].out.iter().find_map(|o| if let Out::Scanned { grid, unread: 0 } = o { grid.clone() } else { None }).unwrap();
    let mut covered = grid.clone();
    covered[4][4] = bingo_core::photo::UNKNOWN;
    for b in [11, 29, 49] {
        n.cmd("host", json!({"op": "mark", "n": b}));
    }
    n.cmd("host", json!({"op": "look", "grid": covered}));
    assert!(n.nodes["host"].out.iter().any(|o| matches!(o, Out::Looked { check } if !check.ok && check.missing == [68])));
    n.cmd("host", json!({"op": "mark", "n": 68}));
    n.cmd("host", json!({"op": "award", "grid": covered, "name": "Tia Lu"}));
    n.run(500);
    let game = n.view("Bia")["game"].clone();
    assert_eq!(game["prizes"][0]["winners"][0]["name"], "Tia Lu");
    // A casa coberta impede a cartela cheia até ser corrigida.
    n.cmd("host", json!({"op": "pause", "on": false}));
    for b in grid.concat().into_iter().filter(|b| ![0, 11, 29, 49, 68].contains(b)) {
        n.cmd("host", json!({"op": "mark", "n": b}));
    }
    n.cmd("host", json!({"op": "award", "grid": covered, "name": "Tia Lu"}));
    n.run(500);
    assert_eq!(n.view("Bia")["game"]["check"]["ok"], false);
    n.cmd("host", json!({"op": "award", "grid": grid, "name": "Tia Lu"}));
    n.run(500);
    assert_eq!(n.view("Bia")["game"]["prizes"][1]["winners"][0]["name"], "Tia Lu");
}

/// O que o orquestrador faria com o número: 4 dígitos dele, e leva e traz as visitas.
fn visit(n: &mut Net, digits: &str, v: &str, seed: u8) -> Option<String> {
    use bingo_core::number::Visitor;
    use rand_chacha::{ChaCha20Rng, rand_core::SeedableRng};
    let (visitor, slot, first) = Visitor::knock(digits, ChaCha20Rng::from_seed([seed; 32])).unwrap();
    assert_eq!(slot, "4821");
    let relay = |d: Value| op(json!({"op": "relay_msg", "d": d.to_string()}));
    let now = n.now;
    let out = n.nodes.get_mut("host").unwrap().e.handle(now, relay(json!({"t": "visit", "v": v, "d": first})));
    let mut reply = None;
    for o in out {
        match &o {
            Out::RelaySend { d } if d.contains(r#""t":"visit""#) => reply = serde_json::from_str::<Value>(d).ok(),
            _ => n.act("host", o),
        }
    }
    let reply = reply?["d"].as_str().unwrap().to_string();
    assert!(!reply.contains(&n.nodes["host"].e.fragment()));
    let (invite, ok) = visitor.enter(&reply)?;
    n.input("host", relay(json!({"t": "visit", "v": v, "d": ok})));
    Some(invite)
}

#[test]
fn numero_da_sala_entrega_o_convite_e_resiste_a_palpites() {
    let mut n = party(13);
    n.cmd("host", json!({"op": "relay_msg", "d": json!({"t": "number", "n": "4821"}).to_string()}));
    n.run(300);
    let number = n.view("host")["number"].as_str().unwrap().to_string();
    assert!(number.len() == 8 && number.starts_with("4821"));
    // Todo participante sabe o número e pode convidar.
    assert!(["Bia", "tv"].iter().all(|x| n.view(x)["number"] == json!(number)));
    let fragment = n.nodes["host"].e.fragment();
    for i in 0..30 {
        let spaced = format!("{} {}", &number[..4], &number[4..]);
        assert_eq!(visit(&mut n, &spaced, &format!("v{i}"), i), Some(fragment.clone()));
    }
    // Dez palpites errados trocam o número.
    let wrong = format!("4821{:04}", (number[4..].parse::<u32>().unwrap() + 1) % 10_000);
    for i in 0..10 {
        assert_eq!(visit(&mut n, &wrong, &format!("w{i}"), i), None);
    }
    assert_eq!(visit(&mut n, &number, "x", 50), None);
    n.run(300);
    let changed = n.view("Bia")["number"].as_str().unwrap().to_string();
    assert_eq!(&changed[..4], "4821");
    // A entrada pelo número fecha por um minuto e, se insistirem, pelo dobro. O QR Code segue valendo.
    assert_eq!(visit(&mut n, &changed, "y", 51), None);
    n.guest("Duda", Role::Guest);
    n.run(61_000);
    assert!(n.same("Duda"));
    assert_eq!(visit(&mut n, &changed, "z", 52), Some(fragment.clone()));
    for i in 0..11 {
        assert_eq!(visit(&mut n, &wrong, &format!("k{i}"), 60 + i), None);
    }
    n.run(61_000);
    let last = n.view("Bia")["number"].as_str().unwrap().to_string();
    assert_eq!(visit(&mut n, &last, "a", 53), None);
    n.run(60_000);
    assert_eq!(visit(&mut n, &last, "b", 54), Some(fragment));
    for bad in ["", "1234", "123456789", "1234567a"] {
        assert!(bingo_core::number::digits(bad).is_none());
    }
}

fn away(n: &Net, name: &str) -> (bool, bool) {
    let host = n.view("host")["people"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["out"] == true;
    (n.view(name)["out"] == true, host)
}

#[test]
fn ficar_de_fora_vale_para_uma_partida() {
    let mut n = party(14);
    n.cmd("Bia", json!({"op": "sit_out", "on": true}));
    n.run(300);
    assert_eq!((away(&n, "Bia"), away(&n, "Caio")), ((true, true), (false, false)));
    // De fora não ganha, nem com a cartela fechada.
    n.balls(75);
    let code = n.view("Bia")["cards"][0]["code"].clone();
    n.cmd("Bia", json!({"op": "claim", "code": code}));
    n.run(300);
    assert!(n.nodes["Bia"].out.iter().any(|o| matches!(o, Out::Notice { ok: false, text } if text.contains("de fora"))));
    // Mudou de ideia: volta na mesma partida, com a mesma cartela.
    n.cmd("Bia", json!({"op": "sit_out", "on": false}));
    n.run(300);
    assert_eq!(away(&n, "Bia"), (false, false));
    n.cmd("Bia", json!({"op": "claim", "code": code}));
    n.run(300);
    assert_eq!(n.view("tv")["game"]["prizes"][0]["winners"][0]["name"], "Bia");

    // Entre partidas pula a próxima e, na seguinte, volta sozinha.
    n.cmd("host", json!({"op": "end"}));
    n.run(300);
    n.cmd("Bia", json!({"op": "sit_out", "on": true}));
    n.run(300);
    n.new_game();
    n.run(300);
    assert_eq!(away(&n, "Bia"), (true, true));
    n.cmd("host", json!({"op": "end"}));
    n.new_game();
    n.run(300);
    assert_eq!(away(&n, "Bia"), (false, false));
}

#[test]
fn ficar_de_fora_chega_mesmo_com_perda_e_sobrevive_a_recarregar() {
    for seed in 20..60 {
        let mut n = party(seed);
        (n.loss, n.dup, n.jitter) = (30, 30, 1_500);
        for on in [true, false, true] {
            n.cmd("Bia", json!({"op": "sit_out", "on": on}));
            n.run(200);
        }
        n.run(40_000);
        assert_eq!(away(&n, "Bia"), (true, true), "semente {seed}");
        let saved = n.nodes["Bia"].e.save();
        n.disconnect("Bia", true);
        n.nodes.remove("Bia");
        n.add("Bia", Engine::restore([7; 32], &saved, true, n.now).unwrap());
        n.run(20_000);
        assert_eq!(away(&n, "Bia"), (true, true), "semente {seed}");
    }
}

#[test]
fn anfitriao_joga_com_as_regras_de_todos() {
    let mut n = party(15);
    let me = |n: &Net| n.view("host")["me"].clone();
    assert!(me(&n).is_null());
    n.cmd("host", json!({"op": "play", "name": "Antônio"}));
    n.globe();
    let code = me(&n)["cards"][0]["code"].clone();
    assert_ne!(code, n.view("Bia")["cards"][0]["code"]);
    // Não aparece como convidado, e a cartela dele não vai para ninguém.
    assert_eq!(n.view("host")["people"].as_array().unwrap().len(), 3);
    assert!(!n.view("Bia").to_string().contains(code.as_str().unwrap()));
    let column: Vec<Value> = me(&n)["cards"][0]["grid"].as_array().unwrap().iter().map(|r| r[0].clone()).collect();
    for b in &column[..4] {
        n.cmd("host", json!({"op": "mark", "n": b}));
    }
    // Falta uma: não ganha. E com o jogo andando não troca de cartela nem saindo e voltando.
    n.cmd("host", json!({"op": "claim", "code": code}));
    assert!(n.nodes["host"].out.iter().any(|o| matches!(o, Out::Notice { ok: false, text } if text.contains(&column[4].to_string()))));
    for v in [json!({"op": "swap"}), json!({"op": "play", "name": null}), json!({"op": "play", "name": "Antônio"})] {
        n.cmd("host", v);
        assert_eq!(me(&n)["cards"][0]["code"], code);
    }
    n.cmd("host", json!({"op": "mark", "n": column[4]}));
    n.cmd("host", json!({"op": "sit_out", "on": true}));
    assert_eq!(me(&n)["out"], true);
    n.cmd("host", json!({"op": "claim", "code": code}));
    assert!(n.view("host")["game"]["prizes"][0]["winners"].as_array().unwrap().is_empty());
    n.cmd("host", json!({"op": "sit_out", "on": false}));
    n.cmd("host", json!({"op": "claim", "code": code}));
    n.run(500);
    assert_eq!(n.view("tv")["game"]["prizes"][0]["winners"][0]["name"], "Antônio");
    // Fechar e abrir o app guarda a cartela; entre partidas pode parar de jogar.
    let saved = n.nodes["host"].e.save();
    assert_eq!(Engine::restore([9; 32], &saved, true, n.now).unwrap().view()["me"]["cards"][0]["code"], code);
    n.cmd("host", json!({"op": "end"}));
    n.cmd("host", json!({"op": "play", "name": null}));
    assert!(me(&n).is_null());
}

#[test]
fn sorteio_do_app_nao_aceita_bola_escolhida() {
    let mut n = party(16);
    n.balls(2);
    let drawn = n.view("host")["game"]["drawn"].clone();
    let other = (1..=75).find(|b| !drawn.as_array().unwrap().contains(&json!(b))).unwrap();
    for v in [json!({"op": "mark", "n": other}), json!({"op": "undo"})] {
        n.cmd("host", v);
        assert_eq!(n.view("host")["game"]["drawn"], drawn);
    }
    // E no globo o app não sorteia, nem sozinho.
    n.globe();
    n.cmd("host", json!({"op": "draw"}));
    n.cmd("host", json!({"op": "auto", "on": true, "interval": 3}));
    n.run(10_000);
    assert_eq!(n.view("Bia")["game"]["drawn"], json!([]));
    assert_eq!(n.view("Bia")["game"]["globe"], true);
}

#[test]
fn configuracoes_mudam_ate_a_primeira_bola() {
    let mut n = party(41);
    n.cmd("Bia", json!({"op": "sit_out", "on": true}));
    n.run(500);
    let (id, cards) = (n.view("host")["game"]["id"].clone(), n.view("Caio")["cards"].clone());
    // Outros prêmios, na mesma partida: ninguém perde a cartela nem a vez de ficar de fora.
    n.cmd("host", json!({"op": "new_game", "mode": "75", "prizes": ["full"], "auto": true, "interval": 60}));
    n.cmd("host", json!({"op": "pause", "on": true}));
    n.cmd("host", json!({"op": "new_game", "mode": "75", "prizes": ["line"], "auto": true, "interval": 3}));
    n.run(5_000);
    let v = n.view("Caio");
    assert_eq!(v["game"]["id"], id);
    assert_eq!(v["game"]["prizes"][0]["prize"], "line");
    assert_eq!(v["game"]["prizes"].as_array().unwrap().len(), 1);
    assert_eq!(v["game"]["drawn"], json!([]), "pausado, não sorteia");
    assert_eq!(v["cards"], cards);
    assert_eq!(n.view("Bia")["out"], true);
    // Trocar o tipo de bingo troca as cartelas.
    n.cmd("host", json!({"op": "new_game", "mode": "90", "auto": false, "interval": 5}));
    n.run(500);
    assert_eq!(n.view("Caio")["cards"][0]["mode"], "90");
    assert!(n.same("Caio"));
    // Depois da primeira bola, configurar é começar outra.
    n.balls(1);
    n.cmd("host", json!({"op": "new_game", "mode": "90", "auto": false, "interval": 5}));
    n.run(500);
    assert_eq!(n.view("Caio")["game"]["id"], id.as_u64().unwrap() + 1);
    assert_eq!(n.view("Bia")["out"], false);
}

/// Com o bingo sozinho ganham todas as cartelas que fecharam primeiro, e só elas, sem ninguém pedir.
#[test]
fn bingo_sozinho_acha_todos_os_ganhadores() {
    let mut ties = 0;
    for seed in 60..72 {
        let mut n = party(seed);
        n.cmd("host", json!({"op": "cards_per_player", "n": 6}));
        n.cmd("Caio", json!({"op": "sit_out", "on": true}));
        n.cmd("host", json!({"op": "play", "name": "Ana"}));
        n.run(300);
        n.cmd("host", json!({"op": "new_game", "mode": "75", "auto": false, "interval": 5, "diagonal": false, "call": true}));
        n.run(300);
        let card = |v: &Value| (v["code"].as_str().unwrap().to_string(), serde_json::from_value::<Grid>(v["grid"].clone()).unwrap());
        let bia = n.view("Bia")["cards"].as_array().unwrap().clone();
        let ana = n.view("host")["me"]["cards"].as_array().unwrap().clone();
        let cards: Vec<_> = bia.iter().chain(&ana).map(card).collect();
        assert_eq!(cards.len(), 12);
        while n.view("host")["game"]["prizes"][1]["winners"] == json!([]) {
            n.cmd("host", json!({"op": "pause", "on": false}));
            n.cmd("host", json!({"op": "draw"}));
        }
        n.run(300);
        let game = n.view("tv")["game"].clone();
        let drawn: Vec<u8> = serde_json::from_value(game["drawn"].clone()).unwrap();
        for (i, prize) in [Prize::Line, Prize::Full].into_iter().enumerate() {
            let at = |g: &Grid| completed_at(Mode::B75, false, prize, g, &drawn);
            let first = cards.iter().filter_map(|(_, g)| at(g)).min().unwrap();
            let mut right: Vec<_> = cards.iter().filter(|(_, g)| at(g) == Some(first)).map(|(c, _)| c.clone()).collect();
            let mut won: Vec<_> = game["prizes"][i]["winners"].as_array().unwrap().iter().map(|w| w["code"].as_str().unwrap().to_string()).collect();
            (right.sort(), won.sort());
            assert_eq!(won, right);
            ties += (won.len() > 1) as usize;
        }
    }
    assert!(ties > 0, "nenhum empate para conferir");
}

#[test]
fn cartelas_de_sistemas_diferentes_nao_se_misturam() {
    let mut n = party(80);
    let sheet = |n: &mut Net, mode: &str| {
        n.cmd("host", json!({"op": "print", "mode": mode, "count": 1}));
        n.nodes["host"].out.iter().rev().find_map(|o| if let Out::Print { cards } = o { Some(cards[0].clone()) } else { None }).unwrap()
    };
    let refused = |n: &mut Net, code: &str| {
        n.nodes.get_mut("host").unwrap().out.clear();
        n.cmd("host", json!({"op": "look", "code": code}));
        n.nodes["host"].out.iter().find_map(|o| if let Out::Notice { text, ok: false } = o { Some(text.clone()) } else { None })
    };
    let (short, ninety) = (sheet(&mut n, "75"), sheet(&mut n, "90"));
    assert_eq!((refused(&mut n, &short.code), refused(&mut n, &short.qr)), (None, None));
    assert!(refused(&mut n, &ninety.code).unwrap().contains("é de 90 bolas"));
    assert!(refused(&mut n, "https://x.example/#1.a.b").unwrap().contains("não é um código de cartela"));

    // Com bola na mesa o sistema não muda; entre partidas muda, com as mesmas cartelas nos celulares.
    n.balls(1);
    n.cmd("host", json!({"op": "codes", "codes": "long"}));
    assert_eq!(n.view("host")["codes"], "short");
    n.cmd("host", json!({"op": "end"}));
    let before = n.view("Bia")["cards"][0].clone();
    n.cmd("host", json!({"op": "codes", "codes": "long"}));
    n.new_game();
    n.run(300);
    let after = n.view("Bia")["cards"][0].clone();
    assert_eq!((n.view("host")["codes"].clone(), &before["grid"]), (json!("long"), &after["grid"]));
    assert_ne!(before["code"], after["code"]);
    let long = sheet(&mut n, "75");
    assert_eq!(refused(&mut n, &long.code), None);
    assert!(refused(&mut n, &short.qr).unwrap().contains("código curto"));
    n.cmd("host", json!({"op": "codes", "codes": "short"}));
    assert!(refused(&mut n, &long.qr).unwrap().contains("código longo"));
}
