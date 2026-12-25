//! Cartelas. O código leva um número de série e uma etiqueta que só o anfitrião sabe calcular:
//! ele refaz a cartela a partir do código, e ninguém consegue inventar uma cartela premiada.
use crate::rules::{Grid, Mode};
use hmac::{Hmac, KeyInit, Mac};
use rand_chacha::{ChaCha20Rng, rand_core::{Rng, SeedableRng}};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const TAG_BITS: u32 = 25;
pub const MAX_SERIAL: u32 = 1 << 24;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Card {
    pub code: String,
    pub mode: Mode,
    pub grid: Grid,
}

fn mac(key: &[u8; 32], what: &[u8], id: u32) -> [u8; 32] {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("tamanho fixo");
    m.update(what);
    m.update(&id.to_be_bytes());
    m.finalize().into_bytes().into()
}

fn tag(key: &[u8; 32], id: u32) -> u64 {
    let t = mac(key, b"bingo/tag", id);
    (u32::from_be_bytes([t[0], t[1], t[2], t[3]]) >> (32 - TAG_BITS)) as u64
}

pub fn card(key: &[u8; 32], mode: Mode, serial: u32) -> Card {
    let id = (serial % MAX_SERIAL) | if mode == Mode::B90 { MAX_SERIAL } else { 0 };
    let bits = ((id as u64) << TAG_BITS) | tag(key, id);
    let chars: String = (0..10).rev().map(|i| ALPHABET[(bits >> (i * 5)) as usize & 31] as char).collect();
    let mut rng = ChaCha20Rng::from_seed(mac(key, b"bingo/grid", id));
    let grid = match mode {
        Mode::B75 => grid75(&mut rng),
        Mode::B90 => grid90(&mut rng),
    };
    Card { code: format!("{}-{}", &chars[..5], &chars[5..]), mode, grid }
}

/// Refaz a cartela do código digitado. `None` se não foi este anfitrião que a emitiu.
pub fn from_code(key: &[u8; 32], text: &str) -> Option<Card> {
    let text = text.to_uppercase();
    let mut bits = 0u64;
    let mut count = 0;
    for ch in text.chars().filter(|c| *c != '-' && !c.is_whitespace()) {
        let ch = match ch {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        bits = (bits << 5) | ALPHABET.iter().position(|a| *a as char == ch)? as u64;
        count += 1;
        if count > 10 {
            return None;
        }
    }
    let id = (bits >> TAG_BITS) as u32;
    if count != 10 || bits & ((1 << TAG_BITS) - 1) != tag(key, id) {
        return None;
    }
    let mode = if id & MAX_SERIAL != 0 { Mode::B90 } else { Mode::B75 };
    Some(card(key, mode, id & (MAX_SERIAL - 1)))
}

/// Inteiro uniforme em 0..n, sem viés.
pub fn below(rng: &mut ChaCha20Rng, n: u32) -> u32 {
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let x = rng.next_u32();
        if x < limit {
            return x % n;
        }
    }
}

fn pick(rng: &mut ChaCha20Rng, from: u8, to: u8, count: usize) -> Vec<u8> {
    let mut pool: Vec<u8> = (from..=to).collect();
    (0..count).map(|_| pool.swap_remove(below(rng, pool.len() as u32) as usize)).collect()
}

fn grid75(rng: &mut ChaCha20Rng) -> Grid {
    let cols: Vec<Vec<u8>> = (0..5).map(|c| pick(rng, c * 15 + 1, c * 15 + 15, 5)).collect();
    let mut g: Grid = (0..5).map(|r| cols.iter().map(|c| c[r]).collect()).collect();
    g[2][2] = 0;
    g
}

fn grid90(rng: &mut ChaCha20Rng) -> Grid {
    // Cada linha tem 5 números; repete até nenhuma das 9 colunas ficar vazia.
    let rows = loop {
        let rows: Vec<Vec<u8>> = (0..3).map(|_| pick(rng, 0, 8, 5)).collect();
        if (0..9).all(|c| rows.iter().any(|r| r.contains(&c))) {
            break rows;
        }
    };
    let mut g = vec![vec![0u8; 9]; 3];
    for c in 0..9u8 {
        let used: Vec<usize> = (0..3).filter(|r| rows[*r].contains(&c)).collect();
        let (from, to) = (if c == 0 { 1 } else { c * 10 }, if c == 8 { 90 } else { c * 10 + 9 });
        let mut nums = pick(rng, from, to, used.len());
        nums.sort();
        for (r, n) in used.into_iter().zip(nums) {
            g[r][c as usize] = n;
        }
    }
    g
}
