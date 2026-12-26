//! Motor do Bingo. Um só código para o iPhone, os navegadores, a TV e os testes.
pub mod cards;
pub mod crypto;
pub mod engine;
pub mod log;
pub mod number;
pub mod photo;
pub mod rules;

use engine::{Engine, In, Role};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::RefCell;

/// QR Code como um caminho de SVG, com margem de 4 módulos.
pub fn qr(text: &str) -> Option<Value> {
    // Link comprido, com passe: menos correção de erro para os quadradinhos ficarem maiores na TV.
    let ecc = if text.len() > 150 { qrcodegen::QrCodeEcc::Low } else { qrcodegen::QrCodeEcc::Medium };
    let q = qrcodegen::QrCode::encode_text(text, ecc).ok()?;
    let mut path = String::new();
    for y in 0..q.size() {
        for x in 0..q.size() {
            if q.get_module(x, y) {
                path += &format!("M{},{}h1v1h-1z", x + 4, y + 4);
            }
        }
    }
    Some(json!({"size": q.size() + 8, "path": path}))
}

/// O texto do primeiro QR Code legível em uma imagem quadrada, um byte de cinza por ponto.
fn scan(size: usize, gray: &[u8]) -> Option<String> {
    if size == 0 || gray.len() != size.checked_mul(size)? {
        return None;
    }
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(size, size, |x, y| gray[y * size + x]);
    image.detect_grids().iter().find_map(|g| g.decode().ok()).map(|(_, text)| text)
}

#[derive(Deserialize)]
#[serde(tag = "fn", rename_all = "snake_case")]
enum Call {
    Host { seed: String, name: String, rtc: bool, now: u64 },
    Join { seed: String, link: String, role: Role, name: String, rtc: bool, now: u64 },
    Restore { seed: String, saved: String, rtc: bool, now: u64 },
    In { now: u64, #[serde(flatten)] input: In },
    View,
    Save,
    Room { link: String },
    Qr { text: String },
    /// Uma imagem da câmera, em base64.
    Scan { size: usize, gray: String },
    /// Entrar pelo número da sala: primeira mensagem e, com a resposta, o convite.
    Knock { number: String, seed: String },
    Enter { reply: String },
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static VISITOR: RefCell<Option<number::Visitor>> = const { RefCell::new(None) };
}

fn call(text: &str) -> Value {
    let call: Call = match serde_json::from_str(text) {
        Ok(c) => c,
        Err(e) => return json!({"error": e.to_string()}),
    };
    ENGINE.with_borrow_mut(|slot| {
        let seed = |s: &str| crypto::unb64_n::<32>(s);
        let made = match call {
            Call::Host { seed: s, name, rtc, now } => seed(&s).map(|s| Engine::host(s, &name, rtc, now)),
            Call::Join { seed: s, link, role, name, rtc, now } => seed(&s).and_then(|s| Engine::join(s, &link, role, &name, rtc, now)),
            Call::Restore { seed: s, saved, rtc, now } => seed(&s).and_then(|s| Engine::restore(s, &saved, rtc, now)),
            Call::Room { link } => return json!({"room": crypto::Room::parse(&link).map(|r| r.id)}),
            Call::Qr { text } => return qr(&text).unwrap_or(Value::Null),
            Call::Scan { size, gray } => return json!({"text": crypto::unb64(&gray).and_then(|g| scan(size, &g))}),
            Call::Knock { number, seed: s } => {
                let knock = seed(&s).and_then(|s| number::Visitor::knock(&number, rand_chacha::rand_core::SeedableRng::from_seed(s)));
                return knock.map_or(Value::Null, |(v, slot, d)| {
                    VISITOR.set(Some(v));
                    json!({"slot": slot, "d": d})
                });
            }
            Call::Enter { reply } => {
                let entered = VISITOR.take().and_then(|v| v.enter(&reply));
                return entered.map_or(Value::Null, |(invite, d)| json!({"fragment": invite, "d": d}));
            }
            Call::In { now, input } => return slot.as_mut().map_or(Value::Null, |e| json!(e.handle(now, input))),
            Call::View => return slot.as_ref().map_or(Value::Null, |e| e.view()),
            Call::Save => return slot.as_ref().map_or(Value::Null, |e| e.save().into()),
        };
        let ok = made.is_some();
        if ok {
            *slot = made;
        }
        json!({"ok": ok, "room": slot.as_ref().filter(|_| ok).map(|e| e.room_id().to_string())})
    })
}

/// Memória para o texto de entrada. `bingo_call` a libera.
#[unsafe(no_mangle)]
pub extern "C" fn bingo_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}

/// Recebe JSON em UTF-8 e devolve o endereço de `[tamanho: u32][JSON]`, a liberar com `bingo_free`.
///
/// # Safety
/// `ptr` e `len` têm de vir de `bingo_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bingo_call(ptr: *mut u8, len: usize) -> *mut u8 {
    let input = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    let out = call(std::str::from_utf8(&input).unwrap_or_default()).to_string();
    let mut buf = (out.len() as u32).to_le_bytes().to_vec();
    buf.extend(out.as_bytes());
    Box::into_raw(buf.into_boxed_slice()) as *mut u8
}

/// # Safety
/// `ptr` tem de vir de `bingo_call`, uma única vez.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bingo_free(ptr: *mut u8) {
    unsafe {
        let len = u32::from_le_bytes(*(ptr as *const [u8; 4])) as usize + 4;
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_o_proprio_qr_code_mesmo_com_sombra() {
        let link = "https://bingo.exemplo.com.br/enter#1.AbCdEfGhIjKlMnOpQrStUv.AbCdEfGhIjKlMnOpQrStUvAbCdEfGhIjKlMnOpQrStUvAbC?t=passe";
        let q = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium).unwrap();
        let size = 480;
        let gray: Vec<u8> = (0..size * size)
            .map(|i| {
                let (x, y) = (i % size, i / size);
                let dark = q.get_module(x as i32 / 7 - 4, y as i32 / 7 - 4);
                // Um lado da imagem recebe menos luz.
                (if dark { 30 } else { 120 }) + (x / 6) as u8
            })
            .collect();
        assert_eq!(scan(size, &gray).as_deref(), Some(link));
        assert_eq!(scan(size, &vec![128; size * size]), None);
        assert_eq!(scan(size, &gray[1..]), None);
    }
}
