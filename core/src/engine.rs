//! Um participante da mesh: anfitrião, convidado ou TV.
//!
//! Não faz E/S. Recebe entradas (`In`) e devolve ações (`Out`) para quem o hospeda executar, por isso
//! roda igual no iPhone, no navegador, na TV e nos testes. Todos começam pelo relay; o anfitrião tenta
//! uma conexão direta com cada um e o tráfego migra quando ela responde. Se ela cair, volta ao relay.
use crate::cards::{self, Card, Codes};
use crate::crypto::{self, Room, b64, unb64, unb64_n};
use crate::log::{Ingest, Log, Record, Signed};
use crate::number;
use crate::photo::{self, Text};
use crate::rules::{Check, Game, Grid, Kind, Mode, Prize};
use ed25519_dalek::SigningKey;
use rand_chacha::{ChaCha20Rng, rand_core::{Rng, SeedableRng}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PING_DIRECT: u64 = 1_500;
const PING_RELAY: u64 = 4_000;
/// Sem resposta pela direta por este tempo: manda pelos dois caminhos.
const SUSPECT: u64 = 2_500;
/// E por este tempo: desiste dela e volta ao relay.
const DIRECT_DEAD: u64 = 5_000;
const TRY_DIRECT: u64 = 15_000;
const AWAY: u64 = 12_000;
const RETRY: u64 = 2_000;
const SYNC_RETRY: u64 = 1_000;
const RELAY_PING: u64 = 5_000;
const RELAY_DEAD: u64 = 13_000;
const LATE: u64 = 2_000;
const MAX_PLAYERS: usize = 100;
const MAX_CARDS: usize = 6;
/// Palpites errados até o número da sala mudar.
const MAX_MISSES: usize = 10;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Host,
    Guest,
    Tv,
}

/// Mensagens entre participantes, sempre dentro de um envelope assinado e cifrado.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "m", rename_all = "snake_case")]
enum Msg {
    Hello { role: Role, name: String, have: u64, rtc: bool },
    Welcome { name: String, cards: Vec<Card> },
    Sync { have: u64 },
    Log { snap: Option<Signed>, events: Vec<Signed> },
    Ping { t: u64, head: u64 },
    Pong { t: u64, head: u64 },
    Claim { id: u64, game: u32, code: String },
    ClaimReply { id: u64, ok: bool, text: String },
    Swap,
    /// Partida de que o convidado fica de fora. O anfitrião devolve o que anotou.
    Skip { skip: Skip },
    /// Número da sala, para qualquer participante poder convidar.
    Number { number: String },
    Signal { sess: u64, data: Value },
}

/// `game` 0 é jogar todas. A escolha de `id` maior vale, mesmo que chegue fora de ordem.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Debug)]
struct Skip {
    id: u64,
    game: u32,
}

#[derive(Serialize, Deserialize)]
struct Body {
    n: u64,
    to: String,
    #[serde(flatten)]
    msg: Msg,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    pk: String,
    s: String,
    b: String,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum In {
    Tick,
    RelayDown,
    RelayMsg { d: String },
    RtcOpen { peer: String, sess: u64 },
    RtcClosed { peer: String, sess: u64 },
    RtcMsg { peer: String, sess: u64, d: String },
    RtcSignal { peer: String, sess: u64, data: Value },
    /// A rede mudou ou o app voltou do segundo plano.
    Wake,
    Rename { name: String },
    // Anfitrião
    NewGame {
        mode: Mode,
        prizes: Option<Vec<Prize>>,
        auto: bool,
        interval: u16,
        #[serde(default)]
        globe: bool,
        #[serde(default = "crate::rules::yes")]
        diagonal: bool,
        #[serde(default)]
        mark: bool,
        #[serde(default)]
        call: bool,
    },
    Draw,
    Mark { n: u8 },
    Undo,
    Auto { on: bool, interval: u16 },
    Pause { on: bool },
    End,
    /// Monta a cartela de papel a partir dos textos lidos em uma foto.
    Photo { passes: Vec<Vec<Text>> },
    /// Confere sem premiar, pelo código (cartelas nossas) ou pelos números (qualquer cartela de papel).
    Look { code: Option<String>, grid: Option<Grid> },
    /// Confere e, se valer, registra o prêmio.
    Award { code: Option<String>, grid: Option<Grid>, name: String },
    CardsPerPlayer { n: usize },
    /// O sistema de código das cartelas da sala.
    Codes { codes: Codes },
    Print { mode: Mode, count: usize },
    /// O anfitrião também joga, com este nome; sem nome, deixa de jogar.
    Play { name: Option<String> },
    // Convidado
    Claim { code: String },
    Swap,
    /// Fica de fora da partida atual ou, entre partidas, da próxima. Depois volta sozinho.
    SitOut { on: bool },
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Out {
    RelaySend { d: String },
    RelayReset,
    RtcStart { peer: String, sess: u64, offer: bool },
    RtcSignal { peer: String, sess: u64, data: Value },
    RtcClose { peer: String, sess: u64 },
    RtcSend { peer: String, sess: u64, d: String },
    /// O estado a guardar mudou.
    Save,
    /// A tela precisa ser redesenhada.
    View,
    /// Um evento novo acabou de valer; serve para voz e animação.
    Event { event: Record },
    Notice { text: String, ok: bool },
    Looked { check: Check },
    Scanned { grid: Option<Grid>, unread: usize },
    Print { cards: Vec<Card> },
}

#[derive(Default, Debug, Clone, PartialEq)]
enum Direct {
    #[default]
    Off,
    Trying { sess: u64, since: u64, open: bool },
    Up { sess: u64, heard: u64 },
}

#[derive(Default)]
struct Peer {
    online: bool,
    role: Option<Role>,
    rtc: bool,
    direct: Direct,
    retry_at: u64,
    fails: u32,
    heard: u64,
    next_ping: u64,
    rtt: Option<u64>,
    head: u64,
    seen: BTreeSet<u64>,
    /// Último bingo respondido, para repetir a resposta sem conferir de novo.
    claim: Option<(u64, bool, String)>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Player {
    name: String,
    serials: Vec<u32>,
    #[serde(default)]
    skip: Skip,
}

#[derive(Serialize, Deserialize, Clone)]
struct HostState {
    card_key: String,
    next_serial: u32,
    next_game: u32,
    per_player: usize,
    #[serde(default)]
    codes: Codes,
    /// Número da sala: 4 dígitos dados pelo orquestrador e 4 nossos.
    #[serde(default)]
    number: Option<String>,
    players: BTreeMap<String, Player>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    sk: String,
    role: Role,
    name: String,
    room: String,
    counter: u64,
    log: Log,
    cards: Vec<Card>,
    #[serde(default)]
    skip: Skip,
    host: Option<HostState>,
}

struct Pending {
    id: u64,
    code: String,
    game: u32,
    retry_at: u64,
}

pub struct Engine {
    sk: SigningKey,
    pub id: String,
    pub role: Role,
    name: String,
    room: Room,
    host_id: String,
    rng: ChaCha20Rng,
    counter: u64,
    now: u64,
    pub log: Log,
    peers: BTreeMap<String, Peer>,
    relay_up: bool,
    relay_heard: u64,
    relay_ping: u64,
    rtc: bool,
    out: Vec<Out>,
    host: Option<HostState>,
    next_ball: u64,
    /// Visitas pelo número que ainda não confirmaram, com a chave de cada uma.
    visits: BTreeMap<String, [u8; 32]>,
    number: Option<String>,
    /// Entrada pelo número fechada até esta hora, e quantas vezes já fechou.
    closed: (u64, u32),
    // Convidado
    cards: Vec<Card>,
    welcomed: bool,
    hello_at: u64,
    sync_at: u64,
    sync_turn: usize,
    claim: Option<Pending>,
    skip: Skip,
    /// Quando repetir o aviso de ficar de fora; `None` se o anfitrião já confirmou.
    skip_at: Option<u64>,
}

fn clean(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(24).collect();
    let n = n.trim();
    if n.is_empty() { "Convidado".into() } else { n.into() }
}

impl Engine {
    fn build(seed: [u8; 32], sk: SigningKey, role: Role, name: &str, room: Room, rtc: bool, now: u64) -> Engine {
        let host_id = crypto::peer_id(&room.host);
        Engine {
            id: crypto::peer_id(&sk.verifying_key().to_bytes()),
            sk, role, name: clean(name), room, host_id,
            rng: ChaCha20Rng::from_seed(seed),
            counter: now * 64,
            now,
            log: Log::default(),
            peers: BTreeMap::new(),
            relay_up: false, relay_heard: now, relay_ping: 0, rtc,
            out: vec![], host: None, next_ball: 0, visits: BTreeMap::new(), number: None, closed: (0, 0),
            cards: vec![], welcomed: false, hello_at: 0, sync_at: 0, sync_turn: 0, claim: None, skip: Skip::default(), skip_at: None,
        }
    }

    fn random<const N: usize>(rng: &mut ChaCha20Rng) -> [u8; N] {
        let mut b = [0; N];
        rng.fill_bytes(&mut b);
        b
    }

    /// `seed` precisa vir do gerador seguro do sistema.
    pub fn host(seed: [u8; 32], name: &str, rtc: bool, now: u64) -> Engine {
        let mut rng = ChaCha20Rng::from_seed(seed);
        let sk = SigningKey::from_bytes(&Self::random(&mut rng));
        let room = Room::new(Self::random(&mut rng), sk.verifying_key().to_bytes());
        let host = HostState {
            card_key: b64(&Self::random::<32>(&mut rng)),
            next_serial: 1, next_game: 1, per_player: 1, codes: Codes::default(), number: None, players: BTreeMap::new(),
        };
        let mut e = Self::build(Self::random(&mut rng), sk, Role::Host, name, room, rtc, now);
        e.host = Some(host);
        e
    }

    pub fn join(seed: [u8; 32], link: &str, role: Role, name: &str, rtc: bool, now: u64) -> Option<Engine> {
        let mut rng = ChaCha20Rng::from_seed(seed);
        let room = Room::parse(link)?;
        let sk = SigningKey::from_bytes(&Self::random(&mut rng));
        (role != Role::Host).then(|| Self::build(Self::random(&mut rng), sk, role, name, room, rtc, now))
    }

    pub fn restore(seed: [u8; 32], saved: &str, rtc: bool, now: u64) -> Option<Engine> {
        let s: Saved = serde_json::from_str(saved).ok()?;
        let sk = SigningKey::from_bytes(&unb64_n(&s.sk)?);
        let mut e = Self::build(seed, sk, s.role, &s.name, Room::parse(&s.room)?, rtc, now);
        e.counter = e.counter.max(s.counter + 1_000);
        e.log = s.log;
        e.cards = s.cards;
        (e.skip, e.skip_at) = (s.skip, (s.skip.id != 0).then_some(0));
        e.host = s.host;
        // Volta pausada: o anfitrião decide quando continuar.
        if let Some(g) = &e.log.state && e.role == Role::Host && g.auto && !g.paused && !g.over {
            e.emit(Kind::Pause { on: true });
        }
        Some(e)
    }

    pub fn save(&self) -> String {
        serde_json::to_string(&Saved {
            sk: b64(&self.sk.to_bytes()), role: self.role, name: self.name.clone(), room: self.room.fragment(),
            counter: self.counter, log: self.log.clone(), cards: self.cards.clone(), skip: self.skip, host: self.host.clone(),
        }).unwrap()
    }

    pub fn room_id(&self) -> &str {
        &self.room.id
    }
    pub fn fragment(&self) -> String {
        self.room.fragment()
    }

    // ---- envio ----

    fn envelope(&mut self, to: &str, msg: Msg) -> String {
        self.counter = (self.counter + 1).max(self.now * 64);
        let b = serde_json::to_string(&Body { n: self.counter, to: to.into(), msg }).unwrap();
        let s = crypto::sign(&self.sk, &format!("bingo/msg/{}", self.room.id), &b);
        let e = Envelope { pk: b64(&self.sk.verifying_key().to_bytes()), s, b };
        let nonce = Self::random(&mut self.rng);
        b64(&self.room.seal(nonce, &serde_json::to_vec(&e).unwrap()))
    }

    fn relay(&mut self, to: &[String], d: String) {
        if self.relay_up && !to.is_empty() {
            self.out.push(Out::RelaySend { d: json!({"t": "msg", "to": to, "d": d}).to_string() });
        }
    }

    /// Manda pelo melhor caminho de agora; pelos dois, se a direta parou de responder.
    fn send(&mut self, to: &str, msg: Msg) {
        let d = self.envelope(to, msg);
        self.route(&[to.to_string()], d);
    }

    fn route(&mut self, to: &[String], d: String) {
        let mut by_relay = vec![];
        for id in to {
            let Some(p) = self.peers.get(id) else { continue };
            if let Direct::Up { sess, heard } = p.direct {
                self.out.push(Out::RtcSend { peer: id.clone(), sess, d: d.clone() });
                if self.now - heard < SUSPECT {
                    continue;
                }
            }
            if p.online {
                by_relay.push(id.clone());
            }
        }
        self.relay(&by_relay, d);
    }

    fn ping_direct(&mut self, id: &str, sess: u64) {
        let msg = Msg::Ping { t: self.now, head: self.log.seq };
        let d = self.envelope(id, msg);
        self.out.push(Out::RtcSend { peer: id.into(), sess, d });
    }

    fn emit(&mut self, kind: Kind) -> bool {
        let done = self.log.append(&self.sk, &self.room.id, self.now, kind);
        match done {
            Ok((signed, rec)) => {
                let to: Vec<String> = self.peers.iter().filter(|(_, p)| p.role.is_some()).map(|(id, _)| id.clone()).collect();
                let d = self.envelope("*", Msg::Log { snap: None, events: vec![signed] });
                self.route(&to, d);
                self.out.push(Out::Event { event: rec });
                self.changed();
                true
            }
            Err(text) => {
                self.notice(text, false);
                false
            }
        }
    }

    fn changed(&mut self) {
        self.out.extend([Out::Save, Out::View]);
    }
    fn notice(&mut self, text: &str, ok: bool) {
        self.out.push(Out::Notice { text: text.into(), ok });
    }

    // ---- entradas ----

    pub fn handle(&mut self, now: u64, input: In) -> Vec<Out> {
        self.now = self.now.max(now);
        match input {
            In::Tick => self.tick(),
            In::RelayDown => self.relay_down(),
            In::RelayMsg { d } => self.relay_msg(&d),
            In::RtcOpen { peer, sess } => {
                if let Some(Direct::Trying { sess: s, open, .. }) = self.peers.get_mut(&peer).map(|p| &mut p.direct) && *s == sess {
                    *open = true;
                    self.ping_direct(&peer, sess);
                }
            }
            In::RtcClosed { peer, sess } => {
                if self.session(&peer) == Some(sess) {
                    self.drop_direct(&peer);
                }
            }
            In::RtcMsg { peer, sess, d } => {
                if self.session(&peer) == Some(sess) {
                    self.packet(&d, Some((peer, sess)));
                }
            }
            In::RtcSignal { peer, sess, data } => {
                if self.session(&peer) == Some(sess) {
                    let d = self.envelope(&peer, Msg::Signal { sess, data });
                    self.relay(&[peer], d);
                }
            }
            In::Wake => {
                for p in self.peers.values_mut() {
                    (p.retry_at, p.fails, p.next_ping) = (0, 0, 0);
                }
                (self.hello_at, self.sync_at) = (0, 0);
                if self.host.is_some() {
                    self.next_ball = self.now + self.interval();
                }
                self.tick();
            }
            In::Rename { name } => {
                self.name = clean(&name);
                (self.welcomed, self.hello_at) = (false, 0);
                self.changed();
            }
            In::Claim { code } if self.host.is_none() => {
                let game = self.log.state.as_ref().map_or(0, |g| g.id);
                self.claim = Some(Pending { id: self.now, code, game, retry_at: 0 });
                self.tick();
            }
            In::Swap if self.role == Role::Guest => {
                let host = self.host_id.clone();
                self.send(&host, Msg::Swap);
            }
            In::SitOut { on } if self.role == Role::Guest => {
                self.skip = Skip { id: self.now.max(self.skip.id + 1), game: if on { self.round() } else { 0 } };
                self.skip_at = Some(0);
                self.out.extend([Out::Save, Out::View]);
                self.tick();
            }
            other => {
                if self.host.is_some() {
                    self.command(other);
                }
            }
        }
        std::mem::take(&mut self.out)
    }

    /// Partida em andamento ou, se não há, a próxima.
    fn round(&self) -> u32 {
        self.log.state.as_ref().map_or(1, |g| {
            let done = g.over || g.prizes.iter().all(|p| !p.winners.is_empty());
            g.id + done as u32
        })
    }

    fn interval(&self) -> u64 {
        self.log.state.as_ref().map_or(0, |g| g.interval as u64 * 1000)
    }

    fn key(&self) -> [u8; 32] {
        unb64_n(&self.host.as_ref().unwrap().card_key).unwrap()
    }

    fn codes(&self) -> Codes {
        self.host.as_ref().unwrap().codes
    }

    fn command(&mut self, input: In) {
        match input {
            In::NewGame { mode, prizes, auto, interval, globe, diagonal, mark, call } => {
                // Até sair a primeira bola, mudar as configurações refaz a mesma partida: quem pediu para
                // ficar de fora dela continua fora, e um sorteio automático pausado segue pausado.
                let open = self.log.state.as_ref().filter(|g| !g.over && g.drawn.is_empty()).map(|g| (g.id, g.paused));
                let host = self.host.as_mut().unwrap();
                let game = open.map_or(host.next_game, |o| o.0);
                host.next_game = host.next_game.max(game + 1);
                let prizes = prizes.filter(|p| !p.is_empty()).unwrap_or(mode.prizes());
                let changed_mode = self.log.state.as_ref().is_some_and(|g| g.mode != mode);
                let interval = interval.clamp(3, 60);
                if self.emit(Kind::New { game, mode, prizes, auto, interval, globe, diagonal, mark, call }) {
                    self.next_ball = self.now + self.interval();
                    // As cartelas valem para os dois modos pelo número de série; ao trocar, reenvia.
                    if changed_mode || game == 1 && open.is_none() {
                        self.deal_all();
                    }
                    if auto && !globe && open.is_some_and(|o| o.1) {
                        self.emit(Kind::Pause { on: true });
                    }
                }
            }
            In::Draw => self.draw(),
            In::Mark { n } if self.log.state.as_ref().is_some_and(|g| g.globe) => {
                self.ball(n);
            }
            In::Undo => {
                if let Some(n) = self.log.state.as_ref().and_then(|g| g.drawn.last().copied()) {
                    self.emit(Kind::Undo { n });
                }
            }
            In::Auto { on, interval } => {
                self.emit(Kind::Auto { on, interval: interval.clamp(3, 60) });
                self.next_ball = self.now + self.interval();
            }
            In::Pause { on } => {
                self.emit(Kind::Pause { on });
                self.next_ball = self.now + self.interval();
            }
            In::End => {
                self.emit(Kind::End);
            }
            In::Photo { passes } => {
                let mode = self.log.state.as_ref().map_or(Mode::B75, |g| g.mode);
                let found = photo::read(mode, &passes);
                let unread = found.as_ref().map_or(0, |f| f.1);
                self.out.push(Out::Scanned { grid: found.map(|f| f.0), unread });
            }
            In::Look { code, grid } => match self.check(code, grid, "") {
                Ok(check) => self.out.push(Out::Looked { check }),
                Err(text) => self.notice(text, false),
            },
            In::Award { code, grid, name } => match self.check(code, grid, &clean(&name)) {
                Ok(check) => {
                    self.emit(Kind::Check { check });
                }
                Err(text) => self.notice(text, false),
            },
            In::CardsPerPlayer { n } => {
                self.host.as_mut().unwrap().per_player = n.clamp(1, MAX_CARDS);
                self.deal_all();
                self.changed();
            }
            In::Codes { .. } if self.playing() => self.notice("O código das cartelas só muda entre as partidas", false),
            In::Codes { codes } => {
                self.host.as_mut().unwrap().codes = codes;
                self.deal_all();
                self.changed();
            }
            In::Print { mode, count } => {
                let (key, codes) = (self.key(), self.codes());
                let cards = self.serials(count.clamp(1, 200)).into_iter().map(|s| cards::card(&key, mode, s, codes)).collect();
                self.out.extend([Out::Print { cards }, Out::Save]);
            }
            // O anfitrião joga com as regras de todos: as cartelas dele são de um jogador como os outros.
            In::Play { name: Some(name) } => {
                let id = self.id.clone();
                let new = Player { name: String::new(), serials: vec![], skip: Skip::default() };
                self.host.as_mut().unwrap().players.entry(id.clone()).or_insert(new).name = clean(&name);
                self.deal(&id);
                self.changed();
            }
            In::Play { name: None } if !self.playing() => {
                self.host.as_mut().unwrap().players.remove(&self.id);
                self.changed();
            }
            In::Swap => self.swap(&self.id.clone()),
            In::SitOut { on } => {
                let game = if on { self.round() } else { 0 };
                if let Some(p) = self.host.as_mut().unwrap().players.get_mut(&self.id) {
                    p.skip.game = game;
                    self.changed();
                }
            }
            In::Claim { code } => {
                let game = self.log.state.as_ref().map_or(0, |g| g.id);
                let (ok, text) = self.claimed(&self.id.clone(), game, &code);
                self.notice(&text, ok);
            }
            _ => {}
        }
    }

    /// Já saiu bola: ninguém troca de cartela.
    fn playing(&self) -> bool {
        self.log.state.as_ref().is_some_and(|g| !g.over && !g.drawn.is_empty())
    }

    fn swap(&mut self, id: &str) {
        if !self.playing() && let Some(p) = self.host.as_mut().unwrap().players.get_mut(id) {
            p.serials.clear();
            self.deal(id);
            self.changed();
        }
    }

    fn draw(&mut self) {
        let Some(g) = self.log.state.as_ref().filter(|g| !g.globe) else { return };
        let left: Vec<u8> = (1..=g.mode.balls()).filter(|n| !g.drawn.contains(n)).collect();
        if left.is_empty() {
            return self.notice("Todas as bolas já saíram", false);
        }
        let n = left[cards::below(&mut self.rng, left.len() as u32) as usize];
        self.ball(n);
        self.next_ball = self.now + self.interval();
    }

    /// Uma bola nova e, se combinado, o bingo de cada cartela dos celulares que ela fechou.
    fn ball(&mut self, n: u8) {
        if !self.emit(Kind::Ball { n }) {
            return;
        }
        let Some(g) = self.log.state.clone().filter(|g| g.call) else { return };
        let (key, codes) = (self.key(), self.codes());
        let playing = self.host.as_ref().unwrap().players.values().filter(|p| p.skip.game != g.id);
        let all: Vec<_> = playing.flat_map(|p| p.serials.iter().map(|s| (p.name.clone(), cards::card(&key, g.mode, *s, codes)))).collect();
        for (name, card) in all {
            // A mesma bola pode fechar mais de um prêmio na mesma cartela.
            while let Some(check) = self.log.state.as_ref().map(|g| g.verify(&name, &card.code, &card.grid)).filter(|c| c.ok) {
                if !self.emit(Kind::Check { check }) {
                    return;
                }
            }
        }
    }

    fn check(&self, code: Option<String>, grid: Option<Grid>, name: &str) -> Result<Check, &'static str> {
        let g = self.log.state.as_ref().ok_or("Comece uma partida primeiro")?;
        if let Some(grid) = grid {
            if !photo::valid(g.mode, &grid) {
                return Err("Há número repetido ou na coluna errada");
            }
            // Cartela de papel não tem código: o nome dela vem dos próprios números.
            let code = format!("PAPEL-{}", crypto::hex(&crypto::digest(&grid.concat())[..3]).to_uppercase());
            return Ok(g.verify(name, &code, &grid));
        }
        let code = code.unwrap_or_default();
        match (cards::codes_of(&code).ok_or("Isso não é um código de cartela do Bingo")?, self.codes()) {
            (Codes::Long, Codes::Short) => return Err("Esta cartela tem código longo, e a sala usa o curto. Os dois não se misturam"),
            (Codes::Short, Codes::Long) => return Err("Esta cartela tem código curto, e a sala usa o longo. Os dois não se misturam"),
            _ => {}
        }
        let card = cards::from_code(&self.key(), &code).ok_or("Código inválido: esta cartela não é desta sala")?;
        match (card.mode, g.mode) {
            (Mode::B90, Mode::B75) => return Err("Esta cartela é de 90 bolas, e a partida é de 75"),
            (Mode::B75, Mode::B90) => return Err("Esta cartela é de 75 bolas, e a partida é de 90"),
            _ => {}
        }
        Ok(g.verify(name, &card.code, &card.grid))
    }

    fn serials(&mut self, n: usize) -> Vec<u32> {
        let host = self.host.as_mut().unwrap();
        let from = host.next_serial;
        host.next_serial += n as u32;
        (from..host.next_serial).collect()
    }

    fn deal_all(&mut self) {
        let ids: Vec<String> = self.host.as_ref().unwrap().players.keys().cloned().collect();
        for id in ids {
            self.deal(&id);
        }
    }

    /// Completa e envia as cartelas de um jogador. As mesmas voltam para quem reconecta.
    fn deal(&mut self, id: &str) {
        let (key, codes) = (self.key(), self.codes());
        let mode = self.log.state.as_ref().map_or(Mode::B75, |g| g.mode);
        let Some(p) = self.host.as_ref().unwrap().players.get(id) else { return };
        let missing = self.host.as_ref().unwrap().per_player.saturating_sub(p.serials.len());
        let extra = self.serials(missing);
        let host = self.host.as_mut().unwrap();
        let p = host.players.get_mut(id).unwrap();
        p.serials.extend(extra);
        p.serials.truncate(host.per_player);
        let (name, cards) = (p.name.clone(), p.serials.iter().map(|s| cards::card(&key, mode, *s, codes)).collect());
        self.send(id, Msg::Welcome { name, cards });
    }

    // ---- relay ----

    fn relay_down(&mut self) {
        self.relay_up = false;
        for p in self.peers.values_mut() {
            p.online = false;
        }
        self.out.push(Out::View);
    }

    fn relay_msg(&mut self, text: &str) {
        self.relay_heard = self.now;
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        let str = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        match v["t"].as_str() {
            Some("challenge") => {
                let sig = crypto::sign(&self.sk, "bingo/relay", &format!("{}\n{}", str("n"), self.room.id));
                let pk = b64(&self.sk.verifying_key().to_bytes());
                self.out.push(Out::RelaySend { d: json!({"t": "auth", "pk": pk, "s": sig}).to_string() });
            }
            Some("ready") => {
                self.relay_up = true;
                self.relay_ping = self.now + RELAY_PING;
                let here: Vec<String> = v["peers"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
                for p in self.peers.values_mut() {
                    p.online = false;
                }
                for id in here {
                    self.arrived(id);
                }
                (self.welcomed, self.hello_at, self.sync_at) = (false, 0, 0);
                if let Some(h) = &self.host {
                    let want = h.number.as_ref().map(|n| &n[..4]);
                    self.out.push(Out::RelaySend { d: json!({"t": "number", "want": want}).to_string() });
                }
                self.out.push(Out::View);
                self.tick();
            }
            Some("number") if self.host.is_some() => {
                let slot = str("n");
                if slot.len() == 4 && slot.bytes().all(|b| b.is_ascii_digit()) {
                    match self.host.as_ref().unwrap().number.clone().filter(|n| n[..4] == slot) {
                        Some(n) => self.numbered(n),
                        None => self.renumber(&slot),
                    }
                }
            }
            Some("visit") if self.host.is_some() => self.visit(str("v"), &str("d")),
            Some("join") => {
                let id = str("id");
                if id == self.host_id {
                    // O anfitrião pode ter reaberto o app: apresenta-se de novo.
                    self.welcomed = false;
                }
                self.arrived(id);
                self.hello_at = 0;
                self.out.push(Out::View);
                self.tick();
            }
            Some("leave") => {
                if let Some(p) = self.peers.get_mut(&str("id")) {
                    p.online = false;
                }
                self.out.push(Out::View);
            }
            Some("msg") => self.packet(&str("d"), None),
            _ => {}
        }
    }

    fn renumber(&mut self, slot: &str) {
        let n = format!("{slot}{:04}", cards::below(&mut self.rng, 10_000));
        self.visits.clear();
        self.numbered(n);
    }

    fn numbered(&mut self, n: String) {
        self.host.as_mut().unwrap().number = Some(n.clone());
        self.number = Some(n.clone());
        let to: Vec<String> = self.peers.iter().filter(|(_, p)| p.role.is_some()).map(|(id, _)| id.clone()).collect();
        let d = self.envelope("*", Msg::Number { number: n });
        self.route(&to, d);
        self.changed();
    }

    /// Alguém digitou o número: responde a primeira mensagem e espera a confirmação.
    fn visit(&mut self, v: String, d: &str) {
        let Some(n) = self.number.clone() else { return };
        if let Some(key) = self.visits.get(&v) {
            if number::confirmed(key, d) {
                self.visits.remove(&v);
            }
            return;
        }
        if self.now >= self.closed.0 && self.visits.len() >= MAX_MISSES {
            // Só trocar o número não basta: quem chuta depressa acerta um deles. A espera dobra a cada vez.
            self.closed = (self.now + (60_000 << self.closed.1.min(10)), self.closed.1 + 1);
            self.renumber(&n[..4]);
        }
        if self.now < self.closed.0 {
            return self.out.push(Out::RelaySend { d: json!({"t": "visit", "v": v, "d": "closed"}).to_string() });
        }
        let invite = self.room.fragment();
        if let Some((d, key)) = number::answer(&n, d, &invite, &mut self.rng) {
            self.visits.insert(v.clone(), key);
            self.out.push(Out::RelaySend { d: json!({"t": "visit", "v": v, "d": d}).to_string() });
        }
    }

    fn arrived(&mut self, id: String) {
        if id != self.id {
            let now = self.now;
            let p = self.peers.entry(id).or_default();
            p.online = true;
            p.heard = now;
            (p.retry_at, p.fails, p.next_ping) = (0, 0, 0);
        }
    }

    // ---- conexão direta ----

    fn session(&self, peer: &str) -> Option<u64> {
        match self.peers.get(peer)?.direct {
            Direct::Off => None,
            Direct::Trying { sess, .. } | Direct::Up { sess, .. } => Some(sess),
        }
    }

    fn drop_direct(&mut self, id: &str) {
        let Some(sess) = self.session(id) else { return };
        let now = self.now;
        let p = self.peers.get_mut(id).unwrap();
        let was_up = matches!(p.direct, Direct::Up { .. });
        p.direct = Direct::Off;
        p.rtt = None;
        p.next_ping = 0; // o próximo ping, já pelo relay, revela o que se perdeu
        p.fails = if was_up { 0 } else { p.fails + 1 };
        p.retry_at = now + (5_000u64 << p.fails.min(5)).min(120_000);
        self.sync_at = 0;
        self.out.extend([Out::RtcClose { peer: id.into(), sess }, Out::View]);
    }

    fn start_direct(&mut self, id: &str, sess: u64, offer: bool) {
        self.drop_direct(id);
        let now = self.now;
        if let Some(p) = self.peers.get_mut(id) {
            p.direct = Direct::Trying { sess, since: now, open: false };
            self.out.push(Out::RtcStart { peer: id.into(), sess, offer });
        }
    }

    // ---- mensagens dos participantes ----

    fn packet(&mut self, d: &str, via: Option<(String, u64)>) {
        let Some(env) = unb64(d).and_then(|c| self.room.open(&c)).and_then(|p| serde_json::from_slice::<Envelope>(&p).ok()) else { return };
        let Some(pk) = unb64_n::<32>(&env.pk) else { return };
        if !crypto::verify(&pk, &format!("bingo/msg/{}", self.room.id), &env.b, &env.s) {
            return;
        }
        let Ok(body) = serde_json::from_str::<Body>(&env.b) else { return };
        let from = crypto::peer_id(&pk);
        if from == self.id || (body.to != self.id && body.to != "*") {
            return;
        }
        let now = self.now;
        // Pela direta só fala o próprio dono dela.
        if via.as_ref().is_some_and(|(peer, _)| *peer != from) || (via.is_none() && !self.peers.contains_key(&from)) {
            return;
        }
        let p = self.peers.get_mut(&from).unwrap();
        p.heard = now;
        let mut migrated = false;
        if let Some((_, sess)) = via {
            migrated = !matches!(p.direct, Direct::Up { .. });
            p.direct = Direct::Up { sess, heard: now };
            p.fails = 0;
        }
        // Repetida (chegou pelos dois caminhos, ou alguém a reenviou) ou velha demais para saber.
        if !p.seen.insert(body.n) || (p.seen.len() > 512 && p.seen.pop_first() == Some(body.n)) {
            return;
        }
        if migrated {
            self.out.push(Out::View);
        }
        self.message(from, body.msg, via.map(|v| v.1));
    }

    fn message(&mut self, from: String, msg: Msg, via: Option<u64>) {
        let from_host = from == self.host_id;
        match msg {
            Msg::Ping { t, head } => {
                let msg = Msg::Pong { t, head: self.log.seq };
                let d = self.envelope(&from, msg);
                match via {
                    Some(sess) => self.out.push(Out::RtcSend { peer: from.clone(), sess, d }),
                    None => self.relay(&[from.clone()], d),
                }
                self.heard_head(&from, head);
            }
            Msg::Pong { t, head } => {
                let rtt = self.now.saturating_sub(t);
                let p = self.peers.get_mut(&from).unwrap();
                // Um pong atrasado do relay não vale como latência da direta.
                if via.is_some() || !matches!(p.direct, Direct::Up { .. }) {
                    p.rtt = Some(rtt);
                    self.out.push(Out::View);
                }
                self.heard_head(&from, head);
            }
            Msg::Sync { have } => {
                let (mut snap, mut events) = self.log.since(have);
                if self.host.is_some() && (events.len() > 25 || (snap.is_none() && events.is_empty())) && have < self.log.seq {
                    (snap, events) = (Some(self.log.snapshot(&self.sk, &self.room.id)), vec![]);
                }
                if snap.is_some() || !events.is_empty() {
                    self.send(&from, Msg::Log { snap, events });
                }
            }
            Msg::Log { snap, events } if self.host.is_none() => {
                let (host, room) = (self.room.host, self.room.id.clone());
                let mut news = vec![];
                let mut fresh = snap.is_some();
                if let Some(s) = snap {
                    fresh = matches!(self.log.restore(&host, &room, s), Ingest::Applied(_));
                }
                let single = events.len() == 1 && !fresh;
                for s in events {
                    if let Ingest::Applied(recs) = self.log.ingest(&host, &room, s) {
                        news.extend(recs);
                    }
                }
                if fresh || !news.is_empty() {
                    // Só o que acabou de acontecer vira voz e animação, não o que foi recuperado.
                    if single && news.len() == 1 {
                        self.out.push(Out::Event { event: news.remove(0) });
                    }
                    self.changed();
                }
            }
            Msg::Welcome { name, cards } if from_host => {
                self.welcomed = true;
                self.name = name;
                self.cards = cards;
                self.changed();
            }
            Msg::ClaimReply { id, ok, text } if from_host => {
                if self.claim.as_ref().is_some_and(|c| c.id == id) {
                    self.claim = None;
                    self.notice(&text, ok);
                    self.out.push(Out::View);
                }
            }
            Msg::Signal { sess, data } => {
                // O anfitrião sempre oferece; quem recebe uma sessão nova só responde.
                if from_host && self.session(&from).is_none_or(|s| sess > s) && data["type"] == "offer" {
                    self.start_direct(&from, sess, false);
                }
                if self.session(&from) == Some(sess) {
                    self.out.push(Out::RtcSignal { peer: from, sess, data });
                }
            }
            Msg::Number { number } if from_host => {
                self.number = Some(number);
                self.out.push(Out::View);
            }
            Msg::Hello { role, name, have, rtc } if self.host.is_some() && role != Role::Host => {
                let p = self.peers.get_mut(&from).unwrap();
                (p.role, p.rtc, p.head) = (Some(role), rtc, have);
                if role == Role::Tv {
                    self.send(&from, Msg::Welcome { name: "TV".into(), cards: vec![] });
                } else {
                    let host = self.host.as_mut().unwrap();
                    let known = host.players.contains_key(&from);
                    if !known && host.players.len() >= MAX_PLAYERS {
                        return;
                    }
                    let name = clean(&name);
                    host.players.entry(from.clone()).or_insert(Player { name: String::new(), serials: vec![], skip: Skip::default() }).name = name;
                    self.deal(&from);
                }
                if let Some(n) = self.number.clone() {
                    self.send(&from, Msg::Number { number: n });
                }
                self.changed();
            }
            Msg::Swap if self.host.is_some() => self.swap(&from),
            Msg::Skip { skip } if self.host.is_some() => {
                if let Some(p) = self.host.as_mut().unwrap().players.get_mut(&from) {
                    if skip.id > p.skip.id {
                        p.skip = skip;
                    }
                    let skip = p.skip;
                    self.send(&from, Msg::Skip { skip });
                    self.changed();
                }
            }
            Msg::Skip { skip } if from_host && skip == self.skip => self.skip_at = None,
            Msg::Claim { id, game, code } if self.host.is_some() => {
                let known = self.peers[&from].claim.clone().filter(|c| c.0 == id);
                let (ok, text) = known.map(|c| (c.1, c.2)).unwrap_or_else(|| self.claimed(&from, game, &code));
                self.peers.get_mut(&from).unwrap().claim = Some((id, ok, text.clone()));
                self.send(&from, Msg::ClaimReply { id, ok, text });
            }
            _ => {}
        }
    }

    /// Bingo pedido por um convidado.
    fn claimed(&mut self, from: &str, game: u32, code: &str) -> (bool, String) {
        let Some(g) = self.log.state.clone() else { return (false, "Não há partida".into()) };
        if g.id != game || g.over {
            return (false, "Essa partida já acabou".into());
        }
        let key = self.key();
        let Some(p) = self.host.as_ref().unwrap().players.get(from).cloned() else { return (false, "Entre na sala primeiro".into()) };
        if p.skip.game == g.id {
            return (false, "Você está de fora desta partida".into());
        }
        let Some(card) = p.serials.iter().map(|s| cards::card(&key, g.mode, *s, self.codes())).find(|c| c.code == code) else {
            return (false, "Essa cartela não é sua".into());
        };
        let check = g.verify(&p.name, code, &card.grid);
        if !check.ok {
            let text = match check.missing.len() {
                0 => "Não há prêmio em disputa".to_string(),
                1 => format!("Ainda falta o {}", check.missing[0]),
                n => format!("Ainda faltam {n} números"),
            };
            return (false, text);
        }
        self.emit(Kind::Check { check });
        (true, "Bingo confirmado!".into())
    }

    fn heard_head(&mut self, from: &str, head: u64) {
        self.peers.get_mut(from).unwrap().head = head;
        if self.host.is_none() && head > self.log.seq {
            self.sync();
        }
    }

    // ---- tempo ----

    fn sync(&mut self) {
        if self.now < self.sync_at {
            return;
        }
        self.sync_at = self.now + SYNC_RETRY;
        // Primeiro o anfitrião; se ele sumiu, qualquer um serve, porque os eventos vão assinados.
        let host_here = self.peers.get(&self.host_id).is_some_and(|p| self.present(p));
        let target = if host_here {
            Some(self.host_id.clone())
        } else {
            let others: Vec<&String> = self.peers.iter().filter(|(_, p)| p.online).map(|(id, _)| id).collect();
            self.sync_turn += 1;
            (!others.is_empty()).then(|| others[self.sync_turn % others.len()].clone())
        };
        if let Some(t) = target {
            let have = self.log.seq;
            self.send(&t, Msg::Sync { have });
        }
    }

    fn present(&self, p: &Peer) -> bool {
        matches!(p.direct, Direct::Up { .. }) || (p.online && self.now - p.heard < AWAY)
    }

    fn tick(&mut self) {
        let now = self.now;
        if self.relay_up {
            if now - self.relay_heard > RELAY_DEAD {
                self.out.push(Out::RelayReset);
                self.relay_down();
                self.relay_heard = now;
            } else if now >= self.relay_ping {
                self.relay_ping = now + RELAY_PING;
                self.out.push(Out::RelaySend { d: r#"{"t":"ping"}"#.into() });
            }
        }
        let ids: Vec<String> = self.peers.keys().cloned().collect();
        for id in ids {
            let p = &self.peers[&id];
            let mine = if self.host.is_some() { p.role.is_some() } else { id == self.host_id };
            match p.direct.clone() {
                Direct::Up { heard, .. } if now - heard > DIRECT_DEAD => self.drop_direct(&id),
                Direct::Trying { since, .. } if now - since > TRY_DIRECT => self.drop_direct(&id),
                Direct::Trying { sess, open: true, .. } => self.ping_direct(&id, sess),
                Direct::Off if self.host.is_some() && self.rtc && p.rtc && p.online && self.relay_up && now >= p.retry_at => {
                    self.start_direct(&id, now, true);
                }
                _ => {}
            }
            let p = self.peers.get_mut(&id).unwrap();
            if mine && now >= p.next_ping {
                let up = matches!(p.direct, Direct::Up { .. });
                p.next_ping = now + if up { PING_DIRECT } else { PING_RELAY };
                if up || p.online {
                    let msg = Msg::Ping { t: now, head: self.log.seq };
                    self.send(&id, msg);
                }
            }
        }
        if self.host.is_none() {
            let host = self.host_id.clone();
            if !self.welcomed && now >= self.hello_at && self.peers.get(&host).is_some_and(|p| p.online) {
                self.hello_at = now + RETRY;
                let msg = Msg::Hello { role: self.role, name: self.name.clone(), have: self.log.seq, rtc: self.rtc };
                self.send(&host, msg);
            }
            let behind = self.log.seq == 0 || self.peers.values().any(|p| p.head > self.log.seq);
            if self.relay_up && behind {
                self.sync();
            }
            if self.skip_at.is_some_and(|at| now >= at) {
                self.skip_at = Some(now + RETRY);
                self.send(&host, Msg::Skip { skip: self.skip });
            }
            if let Some(c) = &mut self.claim && now >= c.retry_at {
                c.retry_at = now + RETRY;
                let msg = Msg::Claim { id: c.id, game: c.game, code: c.code.clone() };
                self.send(&host, msg);
            }
        } else if let Some(g) = &self.log.state && g.auto && !g.paused && !g.over && now >= self.next_ball {
            if now - self.next_ball > LATE {
                // O app estava suspenso: recomeça a contar em vez de soltar uma bola na volta.
                self.next_ball = now + self.interval();
            } else if g.drawn.len() < g.mode.balls() as usize {
                self.draw();
            }
        }
    }

    // ---- tela ----

    pub fn view(&self) -> Value {
        let link = |id: &str| {
            let p = self.peers.get(id);
            let path = match p {
                Some(Peer { direct: Direct::Up { .. }, .. }) => "direct",
                Some(p) if self.relay_up && self.present(p) => "relay",
                _ => "off",
            };
            json!({"path": path, "rtt": p.and_then(|p| p.rtt), "trying": p.is_some_and(|p| matches!(p.direct, Direct::Trying { .. })),
                   "behind": p.map_or(0, |p| self.log.seq.saturating_sub(p.head))})
        };
        let mut v = json!({
            "id": self.id, "role": self.role, "name": self.name, "room": self.room.id, "relay": self.relay_up,
            "seq": self.log.seq, "game": self.log.state, "number": self.number, "fragment": self.room.fragment(),
        });
        if let Some(h) = &self.host {
            let mut people: Vec<Value> = h.players.iter().filter(|(id, _)| **id != self.id).map(|(id, p)| {
                json!({"id": id, "name": p.name, "role": "guest", "cards": p.serials.len(), "out": p.skip.game == self.round(), "link": link(id)})
            }).collect();
            people.extend(self.peers.iter().filter(|(_, p)| p.role == Some(Role::Tv)).map(|(id, _)| {
                json!({"id": id, "name": "TV", "role": "tv", "link": link(id)})
            }));
            v["people"] = people.into();
            v["per_player"] = h.per_player.into();
            v["codes"] = json!(h.codes);
            if let Some(p) = h.players.get(&self.id) {
                let mode = self.log.state.as_ref().map_or(Mode::B75, |g| g.mode);
                let cards: Vec<Card> = p.serials.iter().map(|s| cards::card(&self.key(), mode, *s, h.codes)).collect();
                v["me"] = json!({"name": p.name, "cards": cards, "out": p.skip.game == self.round()});
            }
        } else {
            v["cards"] = json!(self.cards);
            v["welcomed"] = self.welcomed.into();
            v["host"] = link(&self.host_id);
            v["out"] = (self.skip.game == self.round()).into();
            v["claiming"] = self.claim.is_some().into();
        }
        v
    }

    pub fn state(&self) -> Option<&Game> {
        self.log.state.as_ref()
    }
}
