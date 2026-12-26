//! Regras, cartelas e criptografia.
use bingo_core::cards::{Codes, MAX_SERIAL, card, codes_of, from_code};
use bingo_core::crypto::{Room, peer_id};
use bingo_core::rules::*;
use std::collections::HashSet;

const KEY: [u8; 32] = [7; 32];

fn game(mode: Mode, drawn: &[u8]) -> Game {
    let mut s = None;
    apply(&mut s, &Kind::New { game: 1, mode, prizes: mode.prizes(), auto: false, interval: 5, globe: true, diagonal: true, mark: false, call: false }).unwrap();
    for n in drawn {
        apply(&mut s, &Kind::Ball { n: *n }).unwrap();
    }
    s.unwrap()
}

#[test]
fn cartelas_de_75_seguem_o_formato() {
    for s in 0..2000 {
        let g = card(&KEY, Mode::B75, s, Codes::Long).grid;
        assert_eq!((g.len(), g[2][2]), (5, 0));
        for c in 0..5u8 {
            let col: HashSet<u8> = g.iter().map(|r| r[c as usize]).filter(|n| *n != 0).collect();
            assert_eq!(col.len(), if c == 2 { 4 } else { 5 });
            assert!(col.iter().all(|n| (c * 15 + 1..=c * 15 + 15).contains(n)));
        }
    }
}

#[test]
fn cartelas_de_90_seguem_o_formato() {
    for s in 0..2000 {
        let g = card(&KEY, Mode::B90, s, Codes::Long).grid;
        assert!(g.len() == 3 && g.iter().all(|r| r.iter().filter(|n| **n != 0).count() == 5));
        let mut all = HashSet::new();
        for c in 0..9 {
            let col: Vec<u8> = g.iter().map(|r| r[c]).filter(|n| *n != 0).collect();
            assert!(!col.is_empty() && col.windows(2).all(|w| w[0] < w[1]));
            let ok = |n: &u8| if *n == 90 { c == 8 } else { (*n / 10) as usize == c };
            assert!(col.iter().all(ok), "{col:?} na coluna {c}");
            all.extend(col);
        }
        assert_eq!(all.len(), 15);
    }
}

#[test]
fn todo_numero_aparece_com_frequencia_parecida() {
    let mut count = [0u32; 76];
    for s in 0..15_000 {
        card(&KEY, Mode::B75, s, Codes::Long).grid.concat().iter().for_each(|n| count[*n as usize] += 1);
    }
    // Esperado 5000 por número (4000 na coluna N).
    for n in 1..=75 {
        let want = if (31..=45).contains(&n) { 4000 } else { 5000 };
        assert!((count[n] as i32 - want).abs() < 350, "{n}: {}", count[n]);
    }
}

#[test]
fn codigo_refaz_a_mesma_cartela_mesmo_mal_digitado() {
    let mut codes = HashSet::new();
    for mode in [Mode::B75, Mode::B90] {
        let long = [0, 1, 2, 999, MAX_SERIAL - 1].map(|s| (s, Codes::Long));
        let short = [1, 2, 10, 999, 999_999].map(|s| (s, Codes::Short));
        for (s, kind) in long.into_iter().chain(short) {
            let c = card(&KEY, mode, s, kind);
            assert!(codes.insert(c.code.clone()));
            // O formato diz o sistema, digitado ou no QR Code, e a cartela é a mesma nos dois.
            assert_eq!((codes_of(&c.code), codes_of(&c.qr)), (Some(kind), Some(kind)));
            assert_eq!(from_code(&KEY, &c.qr), Some(c.clone()));
            assert_eq!(c.grid, card(&KEY, mode, s, Codes::Long).grid);
            assert_eq!(from_code(&KEY, &c.code), Some(c.clone()));
            let sloppy = c.code.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
            assert_eq!(from_code(&KEY, &sloppy), Some(c));
        }
    }
}

#[test]
fn codigo_inventado_ou_de_outra_sala_nao_vale() {
    let code = card(&KEY, Mode::B75, 5, Codes::Long).code;
    assert_eq!(from_code(&[8; 32], &code), None);
    for bad in ["", "AAAAA", "AAAAA-AAAAA-A", "ÇÇÇÇÇ-ÇÇÇÇÇ", "UUUUU-UUUUU"] {
        assert_eq!(from_code(&KEY, bad), None, "{bad}");
    }
    // Trocar qualquer caractere invalida.
    let abc = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    for i in (0..11).filter(|i| *i != 5) {
        for ch in abc.chars().filter(|c| *c != code.as_bytes()[i] as char) {
            let mut t: Vec<char> = code.chars().collect();
            t[i] = ch;
            assert_eq!(from_code(&KEY, &t.iter().collect::<String>()), None);
        }
    }
}

#[test]
fn codigo_curto_tem_um_so_final_certo_e_diz_o_tipo_de_bingo() {
    for s in 1..40 {
        let both = [Mode::B75, Mode::B90].map(|m| card(&KEY, m, s, Codes::Short));
        let right: Vec<_> = (0..1000).filter_map(|n| from_code(&KEY, &format!("{s}-{n:03}"))).collect();
        assert_eq!(right.len(), 2);
        assert!(both.iter().all(|c| right.contains(c)));
    }
    // No QR Code a etiqueta inteira também tem de bater.
    let qr = card(&KEY, Mode::B75, 14, Codes::Short).qr;
    let last = if qr.ends_with('0') { "1" } else { "0" };
    assert_eq!(from_code(&KEY, &format!("{}{last}", &qr[..qr.len() - 1])), None);
    for bad in ["14", "407", "14-4070", "https://bingo.net.aac.gd/#1.a.b", "PAPEL-A1B2C3", "14-407-9SX"] {
        assert_eq!(from_code(&KEY, bad), None, "{bad}");
    }
    assert_eq!(codes_of("https://bingo.net.aac.gd/#1.a.b"), None);
}

#[test]
fn premios_de_75() {
    let g = card(&KEY, Mode::B75, 1, Codes::Long).grid;
    let col: Vec<u8> = g.iter().map(|r| r[0]).collect();
    let diag: Vec<u8> = (0..5).map(|i| g[i][i]).filter(|n| *n != 0).collect();
    let row: Vec<u8> = g[2].iter().copied().filter(|n| *n != 0).collect();
    for (line, n) in [(&col, 5), (&diag, 4), (&row, 4)] {
        assert_eq!(completed_at(Mode::B75, true, Prize::Line, &g, line), Some(n));
        assert_eq!(completed_at(Mode::B75, true, Prize::Line, &g, &line[1..]), None);
        assert_eq!(missing(Mode::B75, true, Prize::Line, &g, &line[1..]), vec![line[0]]);
    }
    let all: Vec<u8> = g.concat().into_iter().filter(|n| *n != 0).collect();
    assert_eq!(completed_at(Mode::B75, true, Prize::Full, &g, &all), Some(24));
    assert_eq!(missing(Mode::B75, true, Prize::Full, &g, &all[3..]).len(), 3);
}

#[test]
fn premios_de_90_contam_so_linhas_horizontais() {
    let g = card(&KEY, Mode::B90, 1, Codes::Long).grid;
    let rows: Vec<Vec<u8>> = g.iter().map(|r| r.iter().copied().filter(|n| *n != 0).collect()).collect();
    let col: Vec<u8> = g.iter().map(|r| r[4]).filter(|n| *n != 0).collect();
    assert_eq!(completed_at(Mode::B90, true, Prize::Line, &g, &col), None);
    assert_eq!(completed_at(Mode::B90, true, Prize::Line, &g, &rows[1]), Some(5));
    assert_eq!(completed_at(Mode::B90, true, Prize::TwoLines, &g, &rows[1]), None);
    assert_eq!(completed_at(Mode::B90, true, Prize::TwoLines, &g, &rows[1..].concat()), Some(10));
    assert_eq!(completed_at(Mode::B90, true, Prize::Full, &g, &rows.concat()), Some(15));
}

#[test]
fn empate_so_na_mesma_bola() {
    let (a, b) = (card(&KEY, Mode::B75, 1, Codes::Long), card(&KEY, Mode::B75, 2, Codes::Long));
    let first = |c: &bingo_core::cards::Card| c.grid.iter().map(|r| r[0]).collect::<Vec<u8>>();
    let mut drawn = first(&a);
    drawn.extend(first(&b).into_iter().filter(|n| !drawn.contains(n)).collect::<Vec<_>>());
    let mut s = Some(game(Mode::B75, &drawn));
    let win = |s: &Option<Game>, c: &bingo_core::cards::Card| s.as_ref().unwrap().verify("x", &c.code, &c.grid);
    let check = win(&s, &a);
    assert_eq!((check.ok, check.prize), (true, Some(Prize::Line)));
    apply(&mut s, &Kind::Check { check }).unwrap();
    assert!(s.as_ref().unwrap().paused);
    let tie = win(&s, &b);
    assert_eq!((tie.ok, tie.prize), (true, Some(Prize::Line)));
    // Quem já ganhou a linha passa a disputar a cartela cheia.
    assert_eq!((win(&s, &a).ok, win(&s, &a).prize), (false, Some(Prize::Full)));
    apply(&mut s, &Kind::Pause { on: false }).unwrap();
    let next = (1..=75).find(|n| !drawn.contains(n)).unwrap();
    apply(&mut s, &Kind::Ball { n: next }).unwrap();
    assert_eq!((win(&s, &b).ok, win(&s, &b).prize), (false, Some(Prize::Full)));
}

#[test]
fn bolas_invalidas_sao_recusadas_e_desfazer_funciona() {
    let mut s = Some(game(Mode::B75, &[10]));
    for n in [0, 10, 76] {
        assert!(apply(&mut s, &Kind::Ball { n }).is_err());
    }
    assert!(apply(&mut s, &Kind::Undo { n: 9 }).is_err());
    apply(&mut s, &Kind::Pause { on: true }).unwrap();
    assert!(apply(&mut s, &Kind::Ball { n: 11 }).is_err());
    apply(&mut s, &Kind::Undo { n: 10 }).unwrap();
    assert!(s.as_ref().unwrap().drawn.is_empty());
    apply(&mut s, &Kind::End).unwrap();
    assert!(apply(&mut s, &Kind::Ball { n: 11 }).is_err());
    assert!(apply(&mut None, &Kind::Ball { n: 1 }).is_err());
}

#[test]
fn sala_cifra_e_o_link_carrega_o_segredo() {
    let room = Room::new([1; 16], [2; 32]);
    let again = Room::parse(&format!("https://x.example/#{}", room.fragment())).unwrap();
    assert_eq!(again.id, room.id);
    let sealed = room.seal([3; 24], b"bola 42");
    assert_eq!(again.open(&sealed).unwrap(), b"bola 42");
    assert!(!sealed.windows(4).any(|w| w == b"bola"));
    for i in 0..sealed.len() {
        let mut bad = sealed.clone();
        bad[i] ^= 1;
        assert!(room.open(&bad).is_none());
    }
    assert!(Room::new([9; 16], [2; 32]).open(&sealed).is_none());
    // Trocar a chave do anfitrião no link leva a outra sala.
    assert_ne!(Room::new([1; 16], [4; 32]).id, room.id);
    for bad in ["", "#", "#1.a.b", "#2.AQ.AQ", "x"] {
        assert!(Room::parse(bad).is_none());
    }
    assert_ne!(peer_id(&[1; 32]), peer_id(&[2; 32]));
}

#[test]
fn qr_do_link_cabe_com_folga() {
    let link = format!("https://bingo.exemplo.com.br/#{}", Room::new([1; 16], [2; 32]).fragment());
    let qr = bingo_core::qr(&link).unwrap();
    assert!(qr["size"].as_i64().unwrap() <= 53, "{}", qr["size"]);
}

#[test]
fn globo_ou_sorteio_do_app_vale_a_partida_inteira() {
    let new = |globe| Kind::New { game: 1, mode: Mode::B75, prizes: Mode::B75.prizes(), auto: true, interval: 5, globe, diagonal: true, mark: false, call: false };
    let mut s = None;
    apply(&mut s, &new(true)).unwrap();
    assert!(!s.as_ref().unwrap().auto);
    assert!(apply(&mut s, &Kind::Auto { on: true, interval: 5 }).is_err());
    // Desfazer num sorteio do app daria para repetir até sair o número desejado.
    apply(&mut s, &new(false)).unwrap();
    apply(&mut s, &Kind::Ball { n: 10 }).unwrap();
    assert!(apply(&mut s, &Kind::Undo { n: 10 }).is_err());
    assert_eq!(s.unwrap().drawn, [10]);
}

#[test]
fn diagonal_so_vale_se_combinado() {
    let g = card(&[7; 32], Mode::B75, 1, Codes::Long).grid;
    let diagonal: Vec<u8> = (0..5).map(|i| g[i][i]).filter(|n| *n != 0).collect();
    assert_eq!(completed_at(Mode::B75, true, Prize::Line, &g, &diagonal), Some(4));
    assert_eq!(completed_at(Mode::B75, false, Prize::Line, &g, &diagonal), None);
    assert!(!missing(Mode::B75, false, Prize::Line, &g, &diagonal).is_empty());
    // Linha e coluna valem sempre.
    let column: Vec<u8> = g.iter().map(|r| r[0]).collect();
    assert_eq!(completed_at(Mode::B75, false, Prize::Line, &g, &g[0]), Some(5));
    assert_eq!(completed_at(Mode::B75, false, Prize::Line, &g, &column), Some(5));
    // Partida guardada antes de existir a opção: a diagonal valia.
    let old = serde_json::json!({"k": "new", "game": 1, "mode": "75", "prizes": ["line"], "auto": false, "interval": 5});
    let mut s = None;
    apply(&mut s, &serde_json::from_value(old).unwrap()).unwrap();
    diagonal.iter().for_each(|n| apply(&mut s, &Kind::Ball { n: *n }).unwrap());
    assert!(s.unwrap().verify("Bia", "x", &g).ok);
}
