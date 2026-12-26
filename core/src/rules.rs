//! Regras: modos, prêmios e o estado público da partida.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    #[serde(rename = "75")]
    B75,
    #[serde(rename = "90")]
    B90,
}

impl Mode {
    pub fn balls(self) -> u8 {
        match self {
            Mode::B75 => 75,
            Mode::B90 => 90,
        }
    }
    pub fn prizes(self) -> Vec<Prize> {
        match self {
            Mode::B75 => vec![Prize::Line, Prize::Full],
            Mode::B90 => vec![Prize::Line, Prize::TwoLines, Prize::Full],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Prize {
    Line,
    TwoLines,
    Full,
}

/// Linhas da cartela; 0 é casa vazia (90) ou o centro livre (75).
pub type Grid = Vec<Vec<u8>>;

/// Conjuntos de números que valem como linha. Em 75 contam também as colunas e, se combinado, as diagonais.
fn lines(mode: Mode, diagonal: bool, g: &Grid) -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = g.clone();
    if mode == Mode::B75 {
        all.extend((0..5).map(|c| g.iter().map(|r| r[c]).collect()));
        if diagonal {
            all.push((0..5).map(|i| g[i][i]).collect());
            all.push((0..5).map(|i| g[i][4 - i]).collect());
        }
    }
    for l in &mut all {
        l.retain(|n| *n != 0);
    }
    all
}

/// Com quantas bolas sorteadas o conjunto fechou.
fn done_at(nums: &[u8], drawn: &[u8]) -> Option<usize> {
    let mut last = 0;
    for n in nums {
        last = last.max(drawn.iter().position(|d| d == n)? + 1);
    }
    Some(last)
}

/// Com quantas bolas a cartela fez jus ao prêmio, ou `None`.
pub fn completed_at(mode: Mode, diagonal: bool, prize: Prize, g: &Grid, drawn: &[u8]) -> Option<usize> {
    let mut at: Vec<usize> = lines(mode, diagonal, g).iter().filter_map(|l| done_at(l, drawn)).collect();
    at.sort();
    match prize {
        Prize::Line => at.first().copied(),
        Prize::TwoLines => at.get(1).copied(),
        Prize::Full => done_at(&g.concat().into_iter().filter(|n| *n != 0).collect::<Vec<_>>(), drawn),
    }
}

/// Números que ainda faltam para o prêmio, pelo caminho mais curto.
pub fn missing(mode: Mode, diagonal: bool, prize: Prize, g: &Grid, drawn: &[u8]) -> Vec<u8> {
    let need = |l: &Vec<u8>| l.iter().copied().filter(|n| *n != 0 && !drawn.contains(n)).collect::<Vec<u8>>();
    if prize == Prize::Full {
        return need(&g.concat());
    }
    let mut each: Vec<Vec<u8>> = lines(mode, diagonal, g).iter().map(need).collect();
    each.sort_by_key(|l| l.len());
    let mut out = each.into_iter().take(if prize == Prize::Line { 1 } else { 2 }).flatten().collect::<Vec<_>>();
    out.sort();
    out.dedup();
    out
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Winner {
    pub name: String,
    pub code: String,
    /// Quantidade de bolas sorteadas quando ganhou.
    pub balls: usize,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PrizeState {
    pub prize: Prize,
    pub winners: Vec<Winner>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Check {
    pub name: String,
    pub code: String,
    pub prize: Option<Prize>,
    pub ok: bool,
    pub missing: Vec<u8>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Game {
    pub id: u32,
    pub mode: Mode,
    pub prizes: Vec<PrizeState>,
    pub drawn: Vec<u8>,
    pub auto: bool,
    pub interval: u16,
    pub paused: bool,
    pub over: bool,
    pub check: Option<Check>,
    /// As bolas saem de um globo de verdade. Decidido no começo e igual até o fim: quem pudesse
    /// alternar escolheria o número que quisesse no meio do sorteio do app.
    #[serde(default)]
    pub globe: bool,
    /// Nas 75 bolas, a diagonal também vale como linha.
    #[serde(default = "yes")]
    pub diagonal: bool,
    /// Os celulares marcam sozinhos o que já saiu.
    #[serde(default)]
    pub mark: bool,
    /// O bingo sai sozinho para as cartelas dos celulares, sem ninguém pedir.
    #[serde(default)]
    pub call: bool,
}

/// Quem não diz nada sobre a diagonal é de antes de ela ser opcional.
pub(crate) fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Kind {
    New {
        game: u32,
        mode: Mode,
        prizes: Vec<Prize>,
        auto: bool,
        interval: u16,
        #[serde(default)]
        globe: bool,
        #[serde(default = "yes")]
        diagonal: bool,
        #[serde(default)]
        mark: bool,
        #[serde(default)]
        call: bool,
    },
    Ball { n: u8 },
    /// Desfaz a última bola: só no globo de verdade, onde dá para tocar no número errado.
    Undo { n: u8 },
    Auto { on: bool, interval: u16 },
    Pause { on: bool },
    Check { check: Check },
    End,
}

impl Game {
    /// Prêmio em disputa: o que saiu nesta mesma bola ainda aceita empate; senão, o primeiro sem ganhador.
    pub fn open_prizes(&self) -> Vec<Prize> {
        let tie = self.prizes.iter().filter(|p| p.winners.iter().any(|w| w.balls == self.drawn.len()));
        let next = self.prizes.iter().find(|p| p.winners.is_empty());
        tie.chain(next).map(|p| p.prize).collect()
    }

    /// Confere uma cartela contra os prêmios em disputa.
    pub fn verify(&self, name: &str, code: &str, g: &Grid) -> Check {
        let mut check = Check { name: name.into(), code: code.into(), prize: None, ok: false, missing: vec![] };
        for prize in self.open_prizes() {
            let won = self.prizes.iter().any(|p| p.prize == prize && p.winners.iter().any(|w| w.code == code));
            if won {
                continue;
            }
            check.prize = Some(prize);
            check.missing = missing(self.mode, self.diagonal, prize, g, &self.drawn);
            check.ok = completed_at(self.mode, self.diagonal, prize, g, &self.drawn).is_some();
            if check.ok {
                break;
            }
        }
        check
    }
}

/// Aplica um evento. Erro significa que o evento não faz sentido neste estado.
pub fn apply(state: &mut Option<Game>, kind: &Kind) -> Result<(), &'static str> {
    if let Kind::New { game, mode, prizes, auto, interval, globe, diagonal, mark, call } = kind {
        *state = Some(Game {
            id: *game,
            mode: *mode,
            prizes: prizes.iter().map(|p| PrizeState { prize: *p, winners: vec![] }).collect(),
            drawn: vec![],
            auto: *auto && !globe,
            interval: *interval,
            paused: false,
            over: false,
            check: None,
            globe: *globe,
            diagonal: *diagonal,
            mark: *mark,
            call: *call,
        });
        return Ok(());
    }
    let g = state.as_mut().ok_or("sem partida")?;
    match kind {
        Kind::New { .. } => unreachable!(),
        Kind::Ball { n } => {
            if g.over || g.paused {
                return Err("partida parada");
            }
            if *n == 0 || *n > g.mode.balls() || g.drawn.contains(n) {
                return Err("bola inválida");
            }
            g.drawn.push(*n);
            g.check = None;
        }
        Kind::Undo { n } => {
            if g.over || !g.globe || g.drawn.last() != Some(n) {
                return Err("nada a desfazer");
            }
            let had = g.drawn.len();
            g.drawn.pop();
            for p in &mut g.prizes {
                p.winners.retain(|w| w.balls < had);
            }
            g.check = None;
        }
        Kind::Auto { on, interval } => {
            if *on && g.globe {
                return Err("o globo não sorteia sozinho");
            }
            g.auto = *on;
            g.interval = *interval;
        }
        Kind::Pause { on } => {
            if g.over {
                return Err("partida encerrada");
            }
            g.paused = *on;
            if !*on {
                g.check = None;
            }
        }
        Kind::Check { check } => {
            g.paused = true;
            if let (true, Some(prize)) = (check.ok, check.prize) {
                let balls = g.drawn.len();
                if let Some(p) = g.prizes.iter_mut().find(|p| p.prize == prize) {
                    p.winners.push(Winner { name: check.name.clone(), code: check.code.clone(), balls });
                }
            }
            g.check = Some(check.clone());
        }
        Kind::End => {
            g.over = true;
            g.auto = false;
        }
    }
    Ok(())
}
