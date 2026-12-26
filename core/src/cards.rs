//! Cartelas. O código leva um número de série e uma etiqueta que só o anfitrião sabe calcular:
//! ele refaz a cartela a partir do código, e ninguém consegue inventar uma cartela premiada.
use crate::rules::{Grid, Mode};
use hmac::{Hmac, KeyInit, Mac};
use rand_chacha::{ChaCha20Rng, rand_core::{Rng, SeedableRng}};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const TAG_BITS: u32 = 25;
/// Começo do que vai no QR Code da cartela impressa.
const QR: &str = "BINGO:";
pub const MAX_SERIAL: u32 = 1 << 24;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Card {
    pub code: String,
    pub mode: Mode,
    pub grid: Grid,
    /// O que vai no QR Code da cartela impressa.
    #[serde(default)]
    pub qr: String,
}

/// O sistema de código da sala. O formato já diz qual é, e os dois não se misturam.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Codes {
    /// `14-407`: número de série e três dígitos de conferência. Bom de digitar e de ditar.
    #[default]
    Short,
    /// `0000E-9SX02`: número de série e etiqueta de 25 bits. Não dá para inventar.
    Long,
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

/// Os três dígitos do código curto. O último diz o tipo de bingo: par nas 75 bolas, ímpar nas 90.
fn digits(key: &[u8; 32], mode: Mode, id: u32) -> u32 {
    let t = mac(key, b"bingo/short", id);
    u32::from_be_bytes([t[0], t[1], t[2], t[3]]) % 500 * 2 + (mode == Mode::B90) as u32
}

fn base32(bits: u64, count: u32) -> String {
    (0..count).rev().map(|i| ALPHABET[(bits >> (i * 5)) as usize & 31] as char).collect()
}

pub fn card(key: &[u8; 32], mode: Mode, serial: u32, codes: Codes) -> Card {
    let serial = serial % MAX_SERIAL;
    let id = serial | if mode == Mode::B90 { MAX_SERIAL } else { 0 };
    let tag = base32(tag(key, id), 5);
    let mut rng = ChaCha20Rng::from_seed(mac(key, b"bingo/grid", id));
    let grid = match mode {
        Mode::B75 => grid75(&mut rng),
        Mode::B90 => grid90(&mut rng),
    };
    let (code, qr) = match codes {
        Codes::Short => {
            let code = format!("{serial}-{:03}", digits(key, mode, id));
            let qr = format!("{QR}{code}-{tag}");
            (code, qr)
        }
        Codes::Long => {
            let code = format!("{}-{tag}", base32(id as u64, 5));
            let qr = format!("{QR}{code}");
            (code, qr)
        }
    };
    Card { code, mode, grid, qr }
}

/// As partes de um código digitado ou lido do QR Code, sem as letras que se confundem com números.
fn parts(text: &str) -> Vec<String> {
    let text = text.trim().to_uppercase();
    let plain = |c: char| match c {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    };
    let parts = text.strip_prefix(QR).unwrap_or(&text).split('-');
    parts.map(|p| p.chars().filter(|c| !c.is_whitespace()).map(plain).collect::<String>()).filter(|p| !p.is_empty()).collect()
}

/// De que sistema é o código, só pelo formato: `14-407` (no QR Code, `14-407-9SX02`) ou `0000E-9SX02`.
pub fn codes_of(text: &str) -> Option<Codes> {
    let parts = parts(text);
    let all = parts.concat();
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !all.bytes().all(|b| ALPHABET.contains(&b)) {
        return None;
    }
    match parts.as_slice() {
        [serial, check, tag] if number(serial) && serial.len() < 9 && number(check) && check.len() == 3 && tag.len() == 5 => Some(Codes::Short),
        [_] | [_, _] if all.len() == 10 => Some(Codes::Long),
        [_] | [_, _] if (4..10).contains(&all.len()) && number(&all) => Some(Codes::Short),
        _ => None,
    }
}

/// Refaz a cartela do código. `None` se não foi este anfitrião que a emitiu.
pub fn from_code(key: &[u8; 32], text: &str) -> Option<Card> {
    let codes = codes_of(text)?;
    let parts = parts(text);
    let (serial, mode) = match codes {
        Codes::Short => {
            let short = if parts.len() == 3 { parts[..2].concat() } else { parts.concat() };
            let (serial, check) = short.split_at(short.len() - 3);
            (serial.parse().ok()?, if check.parse::<u32>().ok()? % 2 == 1 { Mode::B90 } else { Mode::B75 })
        }
        Codes::Long => {
            let id = parts.concat().bytes().take(5).fold(0, |n, b| n << 5 | ALPHABET.iter().position(|a| *a == b).unwrap() as u32);
            (id & (MAX_SERIAL - 1), if id & MAX_SERIAL != 0 { Mode::B90 } else { Mode::B75 })
        }
    };
    if serial >= MAX_SERIAL {
        return None;
    }
    let card = card(key, mode, serial, codes);
    // O do QR Code traz também a etiqueta inteira.
    let right = self::parts(if parts.len() == 3 { &card.qr } else { &card.code }).concat();
    let given = parts.concat();
    (given.trim_start_matches('0') == right.trim_start_matches('0')).then_some(card)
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
