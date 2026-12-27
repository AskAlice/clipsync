//! Supabase: HTTP to push and pull the latest clip, a websocket for live ones.
use crate::wire::{Pairing, Result};
use serde_json::{Value, json};
use std::{sync::mpsc::Sender, thread, time::{Duration, Instant}};
use tungstenite::{Message, stream::MaybeTlsStream};

#[derive(Clone)]
pub struct Net { pub p: Pairing, pub channel: String }

impl Net {
    fn rpc(&self, f: &str, body: Value) -> Result<Value> {
        let mut r = ureq::post(format!("{}/rest/v1/rpc/{f}", self.p.url))
            .config().timeout_global(Some(Duration::from_secs(15))).build()
            .header("apikey", &self.p.key)
            .send_json(body)?;
        let s = r.body_mut().read_to_string()?;
        Ok(if s.is_empty() { Value::Null } else { serde_json::from_str(&s)? })
    }

    pub fn push(&self, payload: &str) -> Result<()> {
        self.rpc("push_clip", json!({"channel": self.channel, "payload": payload})).map(drop)
    }

    pub fn pull(&self) -> Result<Option<String>> {
        Ok(self.rpc("pull_clip", json!({"channel": self.channel}))?.as_str().map(String::from))
    }

    /// Forwards encrypted payloads forever, reconnecting as needed.
    pub fn listen(self, tx: Sender<String>) {
        let mut wait = 1;
        loop {
            let started = Instant::now();
            if let Err(e) = self.session(&tx) { eprintln!("disconnected: {e}") }
            wait = if started.elapsed() > Duration::from_secs(60) { 1 } else { (wait * 2).min(30) };
            thread::sleep(Duration::from_secs(wait));
        }
    }

    fn session(&self, tx: &Sender<String>) -> Result<()> {
        let base = self.p.url.replacen("http", "ws", 1);
        let url = format!("{base}/realtime/v1/websocket?apikey={}&vsn=1.0.0", self.p.key);
        // Strip the URL from errors: it carries the API key.
        let (mut ws, _) = tungstenite::connect(url).map_err(|e| e.to_string().replace(&self.p.key, "…"))?;
        let tcp = match ws.get_ref() {
            MaybeTlsStream::Plain(s) => s,
            MaybeTlsStream::Rustls(s) => s.get_ref(),
            _ => return Err("unexpected stream type".into()),
        };
        tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(15)))?;

        let topic = format!("realtime:clip:{}", self.channel);
        let send = |event: &str, topic: &str, payload: Value, r: &str| {
            Message::text(json!({"topic": topic, "event": event, "payload": payload, "ref": r, "join_ref": "1"}).to_string())
        };
        ws.send(send("phx_join", &topic, json!({"config": {"broadcast": {"self": false}, "private": false}}), "1"))?;

        let (mut beat, mut heard) = (Instant::now(), Instant::now());
        loop {
            if beat.elapsed() > Duration::from_secs(20) {
                ws.send(send("heartbeat", "phoenix", json!({}), "hb"))?;
                beat = Instant::now();
            }
            if heard.elapsed() > Duration::from_secs(50) { return Err("no heartbeat reply".into()) }
            let text = match ws.read() {
                Ok(Message::Text(t)) => t,
                Ok(Message::Close(_)) => return Err("closed by server".into()),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => continue,
                Err(e) => return Err(e.into()),
            };
            heard = Instant::now();
            let v: Value = serde_json::from_str(&text)?;
            match v["event"].as_str() {
                Some("phx_reply") if v["ref"] == "1" => {
                    if v["payload"]["status"] != "ok" {
                        return Err(format!("could not join: {}", v["payload"]["response"]).into());
                    }
                    println!("connected");
                    // Joined first, then pull: nothing can fall between the two.
                    if let Some(p) = self.pull()? { tx.send(p)? }
                }
                Some("broadcast") => {
                    if let Some(p) = v["payload"]["payload"]["p"].as_str() { tx.send(p.into())? }
                }
                Some("phx_error" | "phx_close") => return Err("channel closed".into()),
                _ => {}
            }
        }
    }
}
