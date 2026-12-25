//! Diário da partida: eventos numerados e assinados pelo anfitrião, e o snapshot para quem chega depois.
use crate::crypto;
use crate::rules::{Game, Kind, apply};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Texto assinado; a assinatura cobre os bytes exatos de `e`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Signed {
    pub e: String,
    pub s: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Record {
    pub seq: u64,
    pub ts: u64,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Snapshot {
    seq: u64,
    state: Option<Game>,
}

#[derive(PartialEq, Debug)]
pub enum Ingest {
    /// Eventos aplicados agora, em ordem (pode incluir os que esperavam uma lacuna fechar).
    Applied(Vec<Record>),
    Duplicate,
    /// Chegou antes da hora: guardado até os anteriores chegarem.
    Waiting,
    Rejected,
}

const MAX_WAITING: usize = 512;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Log {
    pub seq: u64,
    pub state: Option<Game>,
    snap: Option<Signed>,
    events: BTreeMap<u64, Signed>,
    #[serde(skip)]
    waiting: BTreeMap<u64, (Signed, Record)>,
}

fn event_ctx(room: &str) -> String {
    format!("bingo/event/{room}")
}
fn snap_ctx(room: &str) -> String {
    format!("bingo/snapshot/{room}")
}

impl Log {
    /// Anfitrião: cria, assina e aplica o próximo evento.
    pub fn append(&mut self, sk: &SigningKey, room: &str, ts: u64, kind: Kind) -> Result<(Signed, Record), &'static str> {
        apply(&mut self.state, &kind)?;
        self.seq += 1;
        let rec = Record { seq: self.seq, ts, kind };
        let e = serde_json::to_string(&rec).unwrap();
        let signed = Signed { s: crypto::sign(sk, &event_ctx(room), &e), e };
        self.store(&rec, signed.clone());
        Ok((signed, rec))
    }

    pub fn snapshot(&self, sk: &SigningKey, room: &str) -> Signed {
        let e = serde_json::to_string(&Snapshot { seq: self.seq, state: self.state.clone() }).unwrap();
        Signed { s: crypto::sign(sk, &snap_ctx(room), &e), e }
    }

    fn store(&mut self, rec: &Record, signed: Signed) {
        if matches!(rec.kind, Kind::New { .. }) {
            // Uma partida nova não depende de nada anterior.
            self.events.clear();
            self.snap = None;
        }
        self.events.insert(rec.seq, signed);
    }

    pub fn ingest(&mut self, host: &[u8; 32], room: &str, signed: Signed) -> Ingest {
        if !crypto::verify(host, &event_ctx(room), &signed.e, &signed.s) {
            return Ingest::Rejected;
        }
        let Ok(rec) = serde_json::from_str::<Record>(&signed.e) else { return Ingest::Rejected };
        if rec.seq <= self.seq || self.waiting.contains_key(&rec.seq) {
            return Ingest::Duplicate;
        }
        if rec.seq != self.seq + 1 && !matches!(rec.kind, Kind::New { .. }) {
            if self.waiting.len() < MAX_WAITING {
                self.waiting.insert(rec.seq, (signed, rec));
            }
            return Ingest::Waiting;
        }
        self.waiting.insert(rec.seq, (signed, rec.clone()));
        self.seq = rec.seq - 1;
        Ingest::Applied(self.drain())
    }

    /// Aplica os que esperavam e agora estão na vez.
    fn drain(&mut self) -> Vec<Record> {
        self.waiting = self.waiting.split_off(&(self.seq + 1));
        let mut done = vec![];
        while let Some((signed, rec)) = self.waiting.remove(&(self.seq + 1)) {
            // O anfitrião só assina o que aplicou; a sequência avança de qualquer modo.
            let _ = apply(&mut self.state, &rec.kind);
            self.seq = rec.seq;
            self.store(&rec, signed);
            done.push(rec);
        }
        done
    }

    /// Troca o estado pelo do snapshot, só se ele for mais novo.
    pub fn restore(&mut self, host: &[u8; 32], room: &str, signed: Signed) -> Ingest {
        if !crypto::verify(host, &snap_ctx(room), &signed.e, &signed.s) {
            return Ingest::Rejected;
        }
        let Ok(snap) = serde_json::from_str::<Snapshot>(&signed.e) else { return Ingest::Rejected };
        if snap.seq <= self.seq {
            return Ingest::Duplicate;
        }
        self.seq = snap.seq;
        self.state = snap.state;
        self.events.clear();
        self.snap = Some(signed);
        Ingest::Applied(self.drain())
    }

    /// O que falta a quem já tem até `have`. Qualquer participante pode responder, porque tudo vai assinado.
    pub fn since(&self, have: u64) -> (Option<Signed>, Vec<Signed>) {
        if have >= self.seq {
            return (None, vec![]);
        }
        let first = self.events.keys().next().copied().unwrap_or(u64::MAX);
        if first <= have + 1 {
            return (None, self.events.range(have + 1..).map(|(_, s)| s.clone()).collect());
        }
        (self.snap.clone(), self.events.values().cloned().collect())
    }
}
