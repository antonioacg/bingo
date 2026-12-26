//! Leitura de cartelas de papel.
use bingo_core::cards::{Codes, card};
use bingo_core::photo::{Text, UNKNOWN, read, valid};
use bingo_core::rules::{Grid, Mode};

fn photo(name: &str) -> Vec<Vec<Text>> {
    serde_json::from_str(&std::fs::read_to_string(format!("tests/photos/{name}.json")).unwrap()).unwrap()
}

/// Textos de uma cartela girada e com perspectiva, como se viessem da foto.
fn shot(g: &Grid, angle: f64, tilt: f64, skip: impl Fn(usize, usize) -> bool) -> Vec<Text> {
    let place = |x: f64, y: f64| {
        let w = 1.0 + tilt * y / 500.0;
        let (x, y) = (x / w, y / w);
        [900.0 + x * angle.cos() - y * angle.sin(), 900.0 + x * angle.sin() + y * angle.cos()]
    };
    let text = |t: &str, x: f64, y: f64, h: f64| {
        let w = t.len() as f64 * h * 0.6;
        Text { text: t.into(), at: [place(x - w / 2.0, y - h / 2.0), place(x + w / 2.0, y - h / 2.0), place(x - w / 2.0, y + h / 2.0)] }
    };
    let mut out = vec![text("4", 20.0, -60.0, 18.0), text("Nº 12", 200.0, -60.0, 40.0), text("2026", 300.0, 620.0, 40.0)];
    for (r, row) in g.iter().enumerate() {
        for (c, n) in row.iter().enumerate() {
            if *n != 0 && !skip(r, c) {
                out.push(text(&n.to_string(), c as f64 * 100.0, r as f64 * 95.0, 42.0));
            }
        }
    }
    out
}

#[test]
fn cartela_da_foto_real_deitada() {
    let (g, unread) = read(Mode::B75, &photo("mesa-deitada")).unwrap();
    assert_eq!(g, vec![
        vec![13, 22, 35, 56, 72],
        vec![1, 28, 32, 57, 62],
        vec![11, 29, 0, 49, 68],
        vec![9, 17, 37, 48, 67],
        vec![10, 26, 36, 59, 70],
    ]);
    assert_eq!(unread, 0);
    assert!(valid(Mode::B75, &g));
}

#[test]
fn cada_orientacao_sozinha_nao_inventa_numeros() {
    let (full, _) = read(Mode::B75, &photo("mesa-deitada")).unwrap();
    for pass in photo("mesa-deitada") {
        if let Some((g, _)) = read(Mode::B75, &[pass]) {
            for (a, b) in g.concat().iter().zip(full.concat()) {
                assert!(*a == b || *a == UNKNOWN, "{g:?}");
            }
        }
    }
}

#[test]
fn qualquer_giro_e_perspectiva() {
    for s in 0..24u32 {
        let (angle, tilt) = (s as f64 * std::f64::consts::PI / 12.0, 0.12 * (s % 3) as f64 - 0.12);
        for mode in [Mode::B75, Mode::B90] {
            let g = card(&[1; 32], mode, s, Codes::Long).grid;
            assert_eq!(read(mode, &[shot(&g, angle, tilt, |_, _| false)]), Some((g, 0)), "giro {s}");
        }
    }
}

#[test]
fn numeros_cobertos_ficam_em_aberto_no_lugar_certo() {
    for s in 0..20u32 {
        let g = card(&[2; 32], Mode::B75, s, Codes::Long).grid;
        // Uma linha inteira e uma diagonal cobertas por feijões.
        let line = 1 + (s as usize % 3);
        let skip = |r: usize, c: usize| r == line || r == c;
        let (got, unread) = read(Mode::B75, &[shot(&g, 0.3, 0.05, skip)]).unwrap();
        for r in 0..5 {
            for c in 0..5 {
                let want = if (r, c) == (2, 2) { 0 } else if skip(r, c) { UNKNOWN } else { g[r][c] };
                assert_eq!(got[r][c], want, "cartela {s} casa {r},{c}");
            }
        }
        assert_eq!(unread, got.concat().iter().filter(|n| **n == UNKNOWN).count());
        assert!(valid(Mode::B75, &got));
    }
}

#[test]
fn foto_sem_cartela_nao_vira_cartela() {
    assert_eq!(read(Mode::B75, &[]), None);
    let loose = shot(&vec![vec![]], 0.0, 0.0, |_, _| false);
    assert_eq!(read(Mode::B75, &[loose]), None);
}

#[test]
fn correcao_a_mao_e_validada() {
    let g = card(&[1; 32], Mode::B75, 3, Codes::Long).grid;
    assert!(valid(Mode::B75, &g));
    for (r, c, n) in [(0, 0, 16), (0, 0, g[1][0]), (0, 0, 0), (2, 2, 40), (4, 4, 76)] {
        let mut bad = g.clone();
        bad[r][c] = n;
        assert!(!valid(Mode::B75, &bad), "{r},{c}={n}");
    }
    assert!(!valid(Mode::B90, &g) && !valid(Mode::B75, &vec![]));
}
