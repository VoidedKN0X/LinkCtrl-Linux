// SPDX-License-Identifier: GPL-3.0-only
//! KDE Connect network packets: one JSON object per line,
//! `{"id": <ms>, "type": "kdeconnect.ping", "body": {…}, "payloadSize": n, "payloadTransferInfo": {"port": p}}`.

use serde_json::{Map, Value, json};

pub const PROTOCOL_VERSION: i64 = 8;
pub const IDENTITY: &str = "kdeconnect.identity";
pub const PAIR: &str = "kdeconnect.pair";

#[derive(Clone, Debug, Default)]
pub struct Packet {
    pub kind: String,
    pub body: Map<String, Value>,
    /// The payload's size (-1: a stream of unknown length) when the packet comes with one.
    pub payload_size: Option<i64>,
    pub payload_port: Option<u16>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Packet {
    pub fn new(kind: &str, body: Value) -> Self {
        let body = match body {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        Packet { kind: kind.to_string(), body, payload_size: None, payload_port: None }
    }

    /// The line to send, with its newline.
    pub fn to_line(&self) -> Vec<u8> {
        let mut o = json!({"id": now_ms(), "type": self.kind, "body": self.body});
        if let Some(n) = self.payload_size {
            o["payloadSize"] = json!(n);
            o["payloadTransferInfo"] = match self.payload_port {
                Some(p) => json!({"port": p}),
                None => json!({}),
            };
        }
        let mut v = serde_json::to_vec(&o).unwrap_or_default();
        v.push(b'\n');
        v
    }

    pub fn parse(line: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(line).ok()?;
        let kind = v.get("type")?.as_str()?.to_string();
        if kind.is_empty() {
            return None;
        }
        let body = v.get("body").and_then(Value::as_object).cloned().unwrap_or_default();
        let payload_size = v.get("payloadSize").and_then(Value::as_i64).filter(|n| *n != 0 || v.get("payloadTransferInfo").is_some_and(|i| i.get("port").is_some()));
        let payload_port = v.get("payloadTransferInfo").and_then(|i| i.get("port")).and_then(|p| p.as_u64().or_else(|| p.as_str().and_then(|s| s.parse().ok()))).and_then(|p| u16::try_from(p).ok());
        Some(Packet { kind, body, payload_size: if payload_port.is_some() { payload_size.or(Some(-1)) } else { None }, payload_port })
    }

    pub fn str(&self, k: &str) -> Option<&str> {
        self.body.get(k).and_then(Value::as_str)
    }
    pub fn string(&self, k: &str) -> String {
        self.str(k).unwrap_or("").to_string()
    }
    pub fn bool(&self, k: &str) -> bool {
        self.body.get(k).and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true"))).unwrap_or(false)
    }
    pub fn int(&self, k: &str) -> Option<i64> {
        self.body.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.parse().ok())))
    }
    pub fn has(&self, k: &str) -> bool {
        self.body.contains_key(k)
    }
    pub fn strings(&self, k: &str) -> Vec<String> {
        self.body.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
    }
}

/// Device IDs as KDE Connect accepts them: 32 to 38 of [a-zA-Z0-9_-].
pub fn valid_device_id(id: &str) -> bool {
    (32..=38).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Device names without the characters KDE Connect strips, at most 32 characters.
pub fn filter_name(s: &str) -> String {
    s.chars().filter(|c| !"\"',;:.!?()[]<>".contains(*c)).take(32).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut p = Packet::new("kdeconnect.share.request", json!({"filename": "a.txt"}));
        p.payload_size = Some(12);
        p.payload_port = Some(1739);
        let line = p.to_line();
        assert_eq!(*line.last().unwrap(), b'\n');
        let q = Packet::parse(&line).unwrap();
        assert_eq!(q.kind, "kdeconnect.share.request");
        assert_eq!(q.str("filename"), Some("a.txt"));
        assert_eq!(q.payload_size, Some(12));
        assert_eq!(q.payload_port, Some(1739));
        let r = Packet::parse(br#"{"id":1,"type":"kdeconnect.ping","body":{}}"#).unwrap();
        assert!(r.payload_size.is_none());
    }

    /// What other implementations send: the port as text, a size without a port, no body, no type.
    #[test]
    fn lenient_in_strict_out() {
        let p = Packet::parse(br#"{"id":"7","type":"t","body":{"n":3,"on":true,"l":["a",1,"b"]},"payloadSize":5,"payloadTransferInfo":{"port":"1740"}}"#).unwrap();
        assert_eq!((p.payload_size, p.payload_port), (Some(5), Some(1740)));
        assert_eq!((p.int("n"), p.bool("on"), p.bool("missing"), p.has("l")), (Some(3), true, false, true));
        assert_eq!(p.strings("l"), ["a", "b"]);
        // A size but nowhere to fetch it from: no payload.
        let p = Packet::parse(br#"{"type":"t","payloadSize":5}"#).unwrap();
        assert_eq!((p.payload_size, p.payload_port), (None, None));
        // A port without a size: a stream of unknown length.
        let p = Packet::parse(br#"{"type":"t","payloadTransferInfo":{"port":1741}}"#).unwrap();
        assert_eq!((p.payload_size, p.payload_port), (Some(-1), Some(1741)));
        // A port that is no port.
        assert_eq!(Packet::parse(br#"{"type":"t","payloadSize":5,"payloadTransferInfo":{"port":70000}}"#).unwrap().payload_port, None);
        assert!(Packet::parse(br#"{"type":"t"}"#).unwrap().body.is_empty());
        for bad in [&br#"{"type":""}"#[..], br#"{"body":{}}"#, br#"{"type":7}"#, b"[]", b"", b"{\"type\":\"t\"", b"\xff\xfe"] {
            assert!(Packet::parse(bad).is_none(), "{:?}", String::from_utf8_lossy(bad));
        }
        // What we send is one line, whatever the text holds.
        let line = Packet::new("t", json!({"text": "a\nb\r\n\u{2028}c"})).to_line();
        assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(Packet::parse(&line).unwrap().str("text"), Some("a\nb\r\n\u{2028}c"));
    }

    #[test]
    fn ids_and_names() {
        assert!(valid_device_id("0123456789abcdef0123456789abcdef"));
        assert!(!valid_device_id("short"));
        assert!(!valid_device_id("0123456789abcdef0123456789abcde/"));
        assert_eq!(filter_name("Alex's phone (2)!"), "Alexs phone 2");
    }
}
