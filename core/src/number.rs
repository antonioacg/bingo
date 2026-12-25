//! Entrar pelo número da sala.
//!
//! Os 4 primeiros dígitos dizem ao orquestrador qual é a sala; os 4 últimos ele não conhece. Com um
//! PAKE (SPAKE2), quem digita o número e o anfitrião chegam à mesma chave só se os dígitos forem iguais,
//! e o convite viaja cifrado com ela. Errar custa uma tentativa e não revela nada para testar depois.
use crate::crypto::{b64, open, seal, unb64};
use rand_chacha::{ChaCha20Rng, rand_core::Rng};
use spake2::{Ed25519Group, Identity, Password, Spake2};

const AAD: &[u8] = b"bingo/number";

/// O nosso gerador, na versão da interface que a biblioteca espera.
struct Adapter<'a>(&'a mut ChaCha20Rng);
impl rand_core_06::RngCore for Adapter<'_> {
    fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }
    fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }
    fn fill_bytes(&mut self, b: &mut [u8]) {
        self.0.fill_bytes(b)
    }
    fn try_fill_bytes(&mut self, b: &mut [u8]) -> Result<(), rand_core_06::Error> {
        self.0.fill_bytes(b);
        Ok(())
    }
}
impl rand_core_06::CryptoRng for Adapter<'_> {}

fn ids() -> (Identity, Identity) {
    (Identity::new(b"bingo/visitor"), Identity::new(b"bingo/host"))
}

/// Só os dígitos; `None` se não forem 8.
pub fn digits(text: &str) -> Option<String> {
    let d: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    (d.len() == 8 && text.chars().all(|c| c.is_ascii_digit() || " -.".contains(c))).then_some(d)
}

fn nonce(rng: &mut ChaCha20Rng) -> [u8; 24] {
    let mut n = [0; 24];
    rng.fill_bytes(&mut n);
    n
}

/// Quem digitou o número.
pub struct Visitor {
    pake: Spake2<Ed25519Group>,
    rng: ChaCha20Rng,
}

impl Visitor {
    /// Devolve também a sala a chamar e a primeira mensagem.
    pub fn knock(number: &str, mut rng: ChaCha20Rng) -> Option<(Visitor, String, String)> {
        let number = digits(number)?;
        let (a, b) = ids();
        let (pake, first) = Spake2::<Ed25519Group>::start_a_with_rng(&Password::new(&number), &a, &b, Adapter(&mut rng));
        Some((Visitor { pake, rng }, number[..4].into(), b64(&first)))
    }

    /// O convite e a confirmação a mandar de volta. `None` se os dígitos não batem.
    pub fn enter(mut self, reply: &str) -> Option<(String, String)> {
        let (theirs, sealed) = reply.split_once('.')?;
        let key: [u8; 32] = self.pake.finish(&unb64(theirs)?).ok()?.try_into().ok()?;
        let invite = String::from_utf8(open(&key, AAD, &unb64(sealed)?)?).ok()?;
        Some((invite, b64(&seal(&key, AAD, nonce(&mut self.rng), b"ok"))))
    }
}

/// Resposta do anfitrião a uma visita e a chave para conferir a confirmação.
pub fn answer(number: &str, first: &str, invite: &str, rng: &mut ChaCha20Rng) -> Option<(String, [u8; 32])> {
    let (a, b) = ids();
    let (pake, ours) = Spake2::<Ed25519Group>::start_b_with_rng(&Password::new(number), &a, &b, Adapter(rng));
    let key: [u8; 32] = pake.finish(&unb64(first)?).ok()?.try_into().ok()?;
    Some((format!("{}.{}", b64(&ours), b64(&seal(&key, AAD, nonce(rng), invite.as_bytes()))), key))
}

pub fn confirmed(key: &[u8; 32], text: &str) -> bool {
    unb64(text).and_then(|c| open(key, AAD, &c)).is_some_and(|p| p == b"ok")
}
