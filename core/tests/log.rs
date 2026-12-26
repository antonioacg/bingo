//! Ordem, assinatura e recuperação dos eventos.
use bingo_core::log::{Ingest, Log, Signed};
use bingo_core::rules::{Kind, Mode};
use ed25519_dalek::SigningKey;

const ROOM: &str = "sala";

struct Host {
    sk: SigningKey,
    log: Log,
}

impl Host {
    fn new() -> Host {
        Host { sk: SigningKey::from_bytes(&[5; 32]), log: Log::default() }
    }
    fn pk(&self) -> [u8; 32] {
        self.sk.verifying_key().to_bytes()
    }
    fn add(&mut self, kind: Kind) -> Signed {
        self.log.append(&self.sk, ROOM, 0, kind).unwrap().0
    }
    fn game(&mut self, balls: u8) -> Vec<Signed> {
        let id = self.log.state.as_ref().map_or(1, |g| g.id + 1);
        let mut all = vec![self.add(Kind::New { game: id, mode: Mode::B75, prizes: Mode::B75.prizes(), auto: false, interval: 5, globe: false, diagonal: true, mark: false, call: false })];
        all.extend((1..=balls).map(|n| self.add(Kind::Ball { n })));
        all
    }
}

fn applied(i: Ingest) -> usize {
    if let Ingest::Applied(v) = i { v.len() } else { panic!("{i:?}") }
}

#[test]
fn fora_de_ordem_e_repetidos_dao_o_mesmo_estado() {
    let mut h = Host::new();
    let ev = h.game(40);
    for seed in 0..200u64 {
        // Embaralha e repete, de forma reproduzível.
        let mut mix: Vec<Signed> = ev.iter().chain(ev.iter()).cloned().collect();
        let mut x = seed + 1;
        for i in (1..mix.len()).rev() {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            mix.swap(i, (x >> 33) as usize % (i + 1));
        }
        let mut r = Log::default();
        for s in mix {
            assert_ne!(r.ingest(&h.pk(), ROOM, s), Ingest::Rejected);
        }
        assert_eq!((r.seq, &r.state), (h.log.seq, &h.log.state));
    }
}

#[test]
fn evento_adiantado_espera_a_lacuna_fechar() {
    let mut h = Host::new();
    let ev = h.game(4);
    let mut r = Log::default();
    assert_eq!(r.ingest(&h.pk(), ROOM, ev[3].clone()), Ingest::Waiting);
    assert_eq!(r.ingest(&h.pk(), ROOM, ev[3].clone()), Ingest::Duplicate);
    assert_eq!(applied(r.ingest(&h.pk(), ROOM, ev[0].clone())), 1);
    assert_eq!(r.ingest(&h.pk(), ROOM, ev[2].clone()), Ingest::Waiting);
    assert!(r.state.as_ref().unwrap().drawn.is_empty());
    assert_eq!(applied(r.ingest(&h.pk(), ROOM, ev[1].clone())), 3);
    assert_eq!(r.state.as_ref().unwrap().drawn, vec![1, 2, 3]);
    assert_eq!(r.ingest(&h.pk(), ROOM, ev[1].clone()), Ingest::Duplicate);
}

#[test]
fn convidado_nao_forja_sorteio() {
    let mut h = Host::new();
    let ev = h.game(2);
    let mut r = Log::default();
    applied(r.ingest(&h.pk(), ROOM, ev[0].clone()));
    // Assinado por outra pessoa.
    let mut other = Host { sk: SigningKey::from_bytes(&[6; 32]), log: h.log.clone() };
    let forged = other.add(Kind::Ball { n: 50 });
    assert_eq!(r.ingest(&h.pk(), ROOM, forged), Ingest::Rejected);
    assert_eq!(r.restore(&h.pk(), ROOM, other.log.snapshot(&other.sk, ROOM)), Ingest::Rejected);
    // Texto alterado com a assinatura verdadeira.
    let changed = Signed { e: ev[1].e.replace("\"n\":1", "\"n\":7"), s: ev[1].s.clone() };
    assert_ne!(changed.e, ev[1].e);
    assert_eq!(r.ingest(&h.pk(), ROOM, changed), Ingest::Rejected);
    // Verdadeiro, mas de outra sala, ou um snapshot passado por evento.
    assert_eq!(r.ingest(&h.pk(), "outra", ev[1].clone()), Ingest::Rejected);
    assert_eq!(r.ingest(&h.pk(), ROOM, h.log.snapshot(&h.sk, ROOM)), Ingest::Rejected);
    assert_eq!(r.seq, 1);
}

#[test]
fn snapshot_mais_eventos_alcanca_o_anfitriao() {
    let mut h = Host::new();
    let ev = h.game(10);
    let snap = h.log.snapshot(&h.sk, ROOM);
    let later: Vec<Signed> = (20..25).map(|n| h.add(Kind::Ball { n })).collect();
    let mut r = Log::default();
    // Um evento chega antes do snapshot e é aproveitado.
    assert_eq!(r.ingest(&h.pk(), ROOM, later[0].clone()), Ingest::Waiting);
    r.restore(&h.pk(), ROOM, snap.clone());
    assert_eq!(r.seq, 12);
    for s in &later[1..] {
        r.ingest(&h.pk(), ROOM, s.clone());
    }
    assert_eq!(r.state, h.log.state);
    // Snapshot velho não faz o jogo voltar.
    assert_eq!(r.restore(&h.pk(), ROOM, snap), Ingest::Duplicate);
    assert_eq!(r.ingest(&h.pk(), ROOM, ev[3].clone()), Ingest::Duplicate);
    // E quem recebeu por snapshot consegue ajudar um terceiro.
    let (snap, events) = r.since(0);
    let mut third = Log::default();
    third.restore(&h.pk(), ROOM, snap.unwrap());
    events.into_iter().for_each(|s| assert_eq!(applied(third.ingest(&h.pk(), ROOM, s)), 1));
    assert_eq!(third.state, h.log.state);
}

#[test]
fn partida_nova_dispensa_o_passado() {
    let mut h = Host::new();
    h.game(30);
    let second = h.game(2);
    let mut r = Log::default();
    for s in second {
        applied(r.ingest(&h.pk(), ROOM, s));
    }
    assert_eq!((r.seq, r.state), (h.log.seq, h.log.state.clone()));
    let (snap, events) = h.log.since(3);
    assert!(snap.is_none() && events.len() == 3);
    assert_eq!(h.log.since(h.log.seq), (None, vec![]));
}
