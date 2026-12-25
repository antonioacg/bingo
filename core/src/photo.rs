//! Monta a cartela a partir dos textos lidos em uma foto.
//!
//! No bingo a dezena já diz a coluna, então só falta descobrir a linha de cada número. Para isso,
//! procura a grade regular (origem, passo da coluna, passo da linha) que explica o maior número de
//! leituras. Isso aceita papel torto, textos soltos em volta e números cobertos.
use crate::rules::{Grid, Mode};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Casa cujo número não deu para ler.
pub const UNKNOWN: u8 = 255;

#[derive(Deserialize, Debug, Clone)]
pub struct Text {
    pub text: String,
    /// Cantos superior esquerdo, superior direito e inferior esquerdo.
    pub at: [[f64; 2]; 3],
}

type V = [f64; 2];
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}

struct Num {
    n: u8,
    col: f64,
    p: V,
    right: V,
    down: V,
}

pub fn column(mode: Mode, n: u8) -> usize {
    match mode {
        Mode::B75 => (n as usize - 1) / 15,
        Mode::B90 => (n as usize / 10).min(8),
    }
}

/// Números de um texto. "10 26 36" vira três, cada um na sua posição; "Nº 4" não conta.
fn numbers(mode: Mode, t: &Text) -> Vec<Num> {
    let total = t.text.chars().count().max(1) as f64;
    let (right, down) = (sub(t.at[1], t.at[0]), sub(t.at[2], t.at[0]));
    if !t.text.chars().all(|c| c.is_ascii_digit() || c == ' ') || len(right) == 0.0 || len(down) == 0.0 {
        return vec![];
    }
    let mut out = vec![];
    let mut start = 0;
    for word in t.text.split(' ') {
        let mid = (start as f64 + word.len() as f64 / 2.0) / total;
        start += word.len() + 1;
        if let Ok(n) = word.parse::<u8>() && n >= 1 && n <= mode.balls() {
            let p = [0, 1].map(|i| t.at[0][i] + right[i] * mid + down[i] / 2.0);
            out.push(Num { n, col: column(mode, n) as f64, p, right, down });
        }
    }
    out
}

struct Fit {
    grid: Grid,
    count: usize,
    error: f64,
}

fn fit(mode: Mode, texts: &[Text]) -> Option<Fit> {
    let nums: Vec<Num> = texts.iter().flat_map(|t| numbers(mode, t)).take(80).collect();
    let (rows, cols) = if mode == Mode::B75 { (5usize, 5usize) } else { (3, 9) };
    let mut best: Option<Fit> = None;
    for i in 0..nums.len() {
        for j in 0..nums.len() {
            let (a, b) = (&nums[i], &nums[j]);
            // Dois números da mesma coluna dão o passo da linha…
            if a.col != b.col || i == j {
                continue;
            }
            let d = sub(b.p, a.p);
            let tall = len(a.down);
            if dot(d, a.down) < 0.9 * len(d) * tall {
                continue;
            }
            for gap in 1..rows {
                let v = [d[0] / gap as f64, d[1] / gap as f64];
                if !(0.9..6.0).contains(&(len(v) / tall)) {
                    continue;
                }
                // …e um terceiro, de outra coluna, dá o passo da coluna.
                for c in nums.iter().filter(|c| c.col != a.col) {
                    let dc = c.col - a.col;
                    let e = sub(c.p, a.p);
                    for dr in 1 - rows as i32..rows as i32 {
                        let u = [(e[0] - v[0] * dr as f64) / dc, (e[1] - v[1] * dr as f64) / dc];
                        if dot(u, a.right) < 0.9 * len(u) * len(a.right) || !(0.4..3.5).contains(&(len(u) / len(v))) {
                            continue;
                        }
                        if let Some(f) = score(mode, &nums, (rows, cols), a, u, v)
                            && best.as_ref().is_none_or(|b| f.count > b.count || (f.count == b.count && f.error < b.error))
                        {
                            best = Some(f);
                        }
                    }
                }
            }
        }
    }
    best
}

/// Encaixa todos os números na grade proposta e conta quantos concordam com ela.
fn score(mode: Mode, nums: &[Num], (rows, cols): (usize, usize), a: &Num, u: V, v: V) -> Option<Fit> {
    let det = cross(u, v);
    let mut cells: BTreeMap<(i32, usize), (u8, f64)> = BTreeMap::new();
    for m in nums {
        let e = sub(m.p, a.p);
        let (c, r) = (cross(e, v) / det + a.col - m.col, cross(u, e) / det);
        let error = c.abs().max((r - r.round()).abs());
        // Letra de outro tamanho não é da cartela.
        let size = len(m.down) / len(a.down);
        if error < 0.35 && (0.6..1.7).contains(&size) {
            let cell = cells.entry((r.round() as i32, m.col as usize)).or_insert((m.n, error));
            if error < cell.1 {
                *cell = (m.n, error);
            }
        }
    }
    // Das posições possíveis para a primeira linha, a que aproveita mais números.
    let low = cells.keys().next()?.0;
    let mut best: Option<Fit> = None;
    for top in low..=0 {
        let mut grid = vec![vec![if mode == Mode::B75 { UNKNOWN } else { 0 }; cols]; rows];
        let (mut count, mut error) = (0, 0.0);
        for ((r, c), (n, e)) in &cells {
            let r = r - top;
            if r < 0 || r >= rows as i32 || (mode == Mode::B75 && (r, *c) == (2, 2)) {
                continue;
            }
            grid[r as usize][*c] = *n;
            (count, error) = (count + 1, error + e);
        }
        if mode == Mode::B75 {
            grid[2][2] = 0;
        }
        if best.as_ref().is_none_or(|b| count > b.count) {
            best = Some(Fit { grid, count, error });
        }
    }
    best
}

/// A cartela da foto e quantas casas faltou ler, ou `None` se não há cartela reconhecível.
/// Em 90, casas não lidas ficam vazias.
pub fn read(mode: Mode, passes: &[Vec<Text>]) -> Option<(Grid, usize)> {
    let (want, least) = if mode == Mode::B75 { (24, 8) } else { (15, 8) };
    let best = passes.iter().filter_map(|p| fit(mode, p)).max_by(|a, b| a.count.cmp(&b.count).then(b.error.total_cmp(&a.error)))?;
    (best.count >= least).then(|| (best.grid, want - best.count.min(want)))
}

/// Confere o formato de uma cartela de papel, lida ou corrigida à mão.
pub fn valid(mode: Mode, g: &Grid) -> bool {
    let (rows, cols) = if mode == Mode::B75 { (5, 5) } else { (3, 9) };
    if g.len() != rows || g.iter().any(|r| r.len() != cols) {
        return false;
    }
    let mut seen = vec![];
    for (r, row) in g.iter().enumerate() {
        for (c, n) in row.iter().enumerate() {
            if mode == Mode::B75 && (r, c) == (2, 2) {
                if *n != 0 {
                    return false;
                }
                continue;
            }
            match *n {
                0 if mode == Mode::B90 => {}
                UNKNOWN => {}
                n if n >= 1 && n <= mode.balls() && column(mode, n) == c && !seen.contains(&n) => seen.push(n),
                _ => return false,
            }
        }
    }
    mode == Mode::B75 || g.iter().all(|r| r.iter().filter(|n| **n != 0).count() == 5)
}
