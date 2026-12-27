//! The pairing string and the encrypted message format. Must match Wire.kt.
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::{Aead, Payload}};
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub const MAX_TEXT: usize = 100_000;
const MAX_AGE_MS: i64 = 10 * 60 * 1000;
const PREFIX: &str = "clipsync1.";

#[derive(Serialize, Deserialize, Clone)]
pub struct Pairing {
    pub url: String,
    /// Supabase anon / publishable key.
    pub key: String,
    /// base64url of 32 random bytes; everything secret derives from this.
    pub secret: String,
}

impl Pairing {
    pub fn encode(&self) -> String {
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).unwrap()))
    }

    pub fn decode(s: &str) -> Result<Self> {
        let body = s.trim().strip_prefix(PREFIX).ok_or("not a clipsync pairing string")?;
        let p: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body)?)?;
        if !(p.url.starts_with("https://") || p.url.starts_with("http://")) {
            return Err("bad Supabase URL".into());
        }
        Ok(p)
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Msg {
    pub from: String,
    /// Unix milliseconds.
    pub ts: i64,
    /// "clip" or "otp".
    pub kind: String,
    pub text: String,
}

pub struct Crypto {
    cipher: Aes256Gcm,
    pub channel: String,
}

impl Crypto {
    pub fn new(p: &Pairing) -> Result<Self> {
        let secret = URL_SAFE_NO_PAD.decode(&p.secret)?;
        if secret.len() != 32 {
            return Err("pairing secret must be 32 bytes".into());
        }
        let derive = |label: &str| {
            let mut m = <Hmac<sha2::Sha256> as Mac>::new_from_slice(&secret).unwrap();
            m.update(label.as_bytes());
            m.finalize().into_bytes()
        };
        Ok(Self {
            cipher: Aes256Gcm::new(&derive("clipsync v1 encrypt")),
            channel: derive("clipsync v1 channel").iter().map(|b| format!("{b:02x}")).collect(),
        })
    }

    pub fn seal(&self, msg: &Msg) -> String {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).expect("OS random source");
        let msg = serde_json::to_vec(msg).unwrap();
        let ct = self.cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: &msg, aad: self.channel.as_bytes() })
            .expect("AES-GCM encrypt");
        STANDARD.encode([&nonce[..], &ct].concat())
    }

    pub fn open(&self, payload: &str) -> Result<Msg> {
        let raw = STANDARD.decode(payload)?;
        if raw.len() < 28 {
            return Err("message too short".into());
        }
        let (nonce, ct) = raw.split_at(12);
        let pt = self.cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: self.channel.as_bytes() })
            .map_err(|_| "message failed authentication")?;
        Ok(serde_json::from_slice(&pt)?)
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

/// Drops our own messages, repeats, and anything a server could be replaying.
pub struct Inbox { pub me: String, last: std::collections::HashMap<String, i64> }

impl Inbox {
    pub fn new(me: String) -> Self { Self { me, last: Default::default() } }

    pub fn accept(&mut self, m: &Msg, now: i64) -> bool {
        if m.from == self.me || (now - m.ts).abs() > MAX_AGE_MS { return false }
        let last = self.last.entry(m.from.clone()).or_insert(0);
        if m.ts <= *last { return false }
        *last = m.ts;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypto() -> Crypto {
        Crypto::new(&Pairing { url: "https://x".into(), key: "k".into(), secret: URL_SAFE_NO_PAD.encode([7u8; 32]) }).unwrap()
    }
    fn msg(from: &str, ts: i64) -> Msg {
        Msg { from: from.into(), ts, kind: "clip".into(), text: "héllo 👋\n\"q\"/".into() }
    }

    #[test]
    fn seal_open_and_tamper() {
        let c = crypto();
        let s = c.seal(&msg("a", 1));
        assert_eq!(c.open(&s).unwrap(), msg("a", 1));
        assert_ne!(s, c.seal(&msg("a", 1)), "nonce must be fresh");
        let mut raw = STANDARD.decode(&s).unwrap();
        for i in [0, 15, raw.len() - 1] {
            raw[i] ^= 1;
            assert!(c.open(&STANDARD.encode(&raw)).is_err());
            raw[i] ^= 1;
        }
        assert!(c.open("AAAA").is_err());
    }

    /// Sealed by Wire.kt; WireTest.kt opens one sealed here.
    #[test]
    fn opens_android_message() {
        assert_eq!(crypto().open(include_str!("../../testdata/from_kotlin.txt").trim()).unwrap(), msg("fixture", 1));
    }

    #[test]
    fn channel_is_stable() {
        assert_eq!(crypto().channel, include_str!("../../testdata/channel.txt").trim());
    }

    /// `cargo test -- --ignored` rewrites the fixture the Android tests read.
    #[test]
    #[ignore]
    fn write_fixture() {
        std::fs::write("../testdata/from_rust.txt", crypto().seal(&msg("fixture", 1))).unwrap();
        std::fs::write("../testdata/channel.txt", crypto().channel).unwrap();
    }

    #[test]
    fn inbox_filters() {
        let mut i = Inbox::new("me".into());
        let now = 1_000_000_000;
        assert!(!i.accept(&msg("me", now), now));
        assert!(i.accept(&msg("a", now), now));
        assert!(!i.accept(&msg("a", now), now), "repeat");
        assert!(!i.accept(&msg("a", now - 5), now), "older than last seen");
        assert!(i.accept(&msg("b", now - 5), now), "other device is independent");
        assert!(!i.accept(&msg("c", now - MAX_AGE_MS - 1), now), "stale");
        assert!(!i.accept(&msg("d", now + MAX_AGE_MS + 1), now), "future");
    }

    #[test]
    fn pairing_round_trip() {
        let p = Pairing { url: "https://x".into(), key: "k".into(), secret: "s".into() };
        assert_eq!(Pairing::decode(&format!(" {}\n", p.encode())).unwrap().url, "https://x");
        assert!(Pairing::decode("nope").is_err());
    }
}
