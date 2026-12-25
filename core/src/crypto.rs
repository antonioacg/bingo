//! Sala, identidade e envelopes. O relay só enxerga o resultado de `Room::seal`.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::{Aead, Payload}};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

pub fn b64(b: &[u8]) -> String {
    B64.encode(b)
}
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    B64.decode(s).ok()
}
pub fn unb64_n<const N: usize>(s: &str) -> Option<[u8; N]> {
    unb64(s)?.try_into().ok()
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn digest(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

/// Endereço de um participante: resumo da chave pública, que o orquestrador e os outros conferem.
pub fn peer_id(pk: &[u8; 32]) -> String {
    let h = Sha256::new().chain_update(b"bingo/peer").chain_update(pk).finalize();
    hex(&h[..12])
}

pub fn sign(sk: &SigningKey, context: &str, text: &str) -> String {
    b64(&sk.sign(format!("{context}\n{text}").as_bytes()).to_bytes())
}
pub fn verify(pk: &[u8; 32], context: &str, text: &str, sig: &str) -> bool {
    let (Ok(pk), Some(sig)) = (VerifyingKey::from_bytes(pk), unb64_n::<64>(sig)) else { return false };
    pk.verify_strict(format!("{context}\n{text}").as_bytes(), &Signature::from_bytes(&sig)).is_ok()
}

#[derive(Clone)]
pub struct Room {
    pub secret: [u8; 16],
    pub host: [u8; 32],
    pub id: String,
    key: [u8; 32],
}

impl Room {
    pub fn new(secret: [u8; 16], host: [u8; 32]) -> Room {
        let derive = |what: &[u8]| -> [u8; 32] {
            // HKDF-SHA256 (RFC 5869) com um bloco: extract com a chave do anfitrião como sal, depois expand.
            let mut m = Hmac::<Sha256>::new_from_slice(&host).unwrap();
            m.update(&secret);
            let prk = m.finalize().into_bytes();
            let mut m = Hmac::<Sha256>::new_from_slice(&prk).unwrap();
            m.update(what);
            m.update(&[1]);
            m.finalize().into_bytes().into()
        };
        Room { secret, host, id: hex(&derive(b"bingo/room")[..16]), key: derive(b"bingo/key") }
    }

    /// Parte depois do `#` no link: o navegador nunca a envia ao servidor.
    pub fn fragment(&self) -> String {
        format!("1.{}.{}", b64(&self.secret), b64(&self.host))
    }
    pub fn parse(link: &str) -> Option<Room> {
        let frag = link.rsplit('#').next()?;
        // Depois do `?` vem o passe com prazo, que é da entrada do servidor e não da sala.
        let mut p = frag.split('?').next()?.split('.');
        if p.next()? != "1" {
            return None;
        }
        let room = Room::new(unb64_n(p.next()?)?, unb64_n(p.next()?)?);
        p.next().is_none().then_some(room)
    }

    pub fn seal(&self, nonce: [u8; 24], plain: &[u8]) -> Vec<u8> {
        seal(&self.key, self.id.as_bytes(), nonce, plain)
    }
    pub fn open(&self, data: &[u8]) -> Option<Vec<u8>> {
        open(&self.key, self.id.as_bytes(), data)
    }
}

/// XChaCha20-Poly1305, com o nonce na frente.
pub fn seal(key: &[u8; 32], aad: &[u8], nonce: [u8; 24], plain: &[u8]) -> Vec<u8> {
    let mut out = nonce.to_vec();
    out.extend(XChaCha20Poly1305::new(&(*key).into()).encrypt(&nonce.into(), Payload { msg: plain, aad }).expect("cifrar"));
    out
}
pub fn open(key: &[u8; 32], aad: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let (nonce, msg) = data.split_at_checked(24)?;
    let nonce: [u8; 24] = nonce.try_into().ok()?;
    XChaCha20Poly1305::new(&(*key).into()).decrypt(&nonce.into(), Payload { msg, aad }).ok()
}
