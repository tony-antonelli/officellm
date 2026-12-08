const INITIAL: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
const STATE: [u32; 8] = [
    0xfd9fbea2, 0x91243ce7, 0xbe499094, 0xcd2e1e0a, 0x6c006f49, 0x4bd35ab, 0xfeb0a7e4, 0x3effbd2,
];
const SCHEDULE: [u32; 14] = [
    0xeb24bf9e, 0x1558691f, 0xa0c09ee2, 0xcfa32ba, 0xa622ee8c, 0xd1dd9491, 0xc0dd25a0, 0xf9e70ab6,
    0xf0c31573, 0x7058ce4e, 0x7188e606, 0xe5ab33, 0xd258b060, 0x72766564,
];
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0xfc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x6ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
const ADJ: u32 = 0xc9dc06a7;
const S0_ADJ: u32 = 0x59c0b80;
const S1_ADJ: u32 = 0xb92c0;
const CS64: [(u32, u32); 14] = [
    (0xe82e91b1, 0xb32700d0),
    (0x44de24c6, 0x88dff51d),
    (0x3beb65bc, 0x29514038),
    (0xc89c5933, 0xb328cbdf),
    (0x8d1ec211, 0xd405b4d5),
    (0x314ef5d5, 0x26e55f3c),
    (0xe92491b1, 0x607801c6),
    (0xf0a5b9d5, 0x82b2c1fb),
    (0x6064cf3, 0xfa51a3da),
    (0xda79fa60, 0x207cc464),
    (0xbed20560, 0x3c3c74f3),
    (0x89f9c9f8, 0xd2d14b61),
    (0x35fa38c6, 0xbb04a2c1),
    (0xcb49e3c6, 0xc5626167),
];
const CS64_FACTOR: u32 = 0x82893933;
const CS64_ADJ0: u32 = 0xf2f90b1a;
const CS64_ADJ1: u32 = 0xb1a0000;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::Message;

use crate::error::{AppError, AppResult};

const TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const WSS: &str = "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1";
const CHROMIUM: &str = "143.0.3650.75";
const WIN_EPOCH: u64 = 11_644_473_600;

fn s0(x: u32) -> u32 {
    x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3)
}

fn s1(x: u32) -> u32 {
    x.rotate_right(17) ^ x.rotate_right(19) ^ (x >> 10)
}

fn expand(w: &mut Vec<u32>, from: usize) {
    for i in from..64 {
        let v = s1(w[i - 2])
            .wrapping_add(w[i - 7])
            .wrapping_add(s0(w[i - 15]))
            .wrapping_add(w[i - 16]);
        w.push(v);
    }
}

fn rounds(state: [u32; 8], w: &[u32], first: usize) -> [u32; 8] {
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
    for i in first..64 {
        let k = if first == 14 && i == 14 { ADJ } else { K[i] };
        let t1 = h
            .wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
            .wrapping_add(g ^ (e & (f ^ g)))
            .wrapping_add(k)
            .wrapping_add(w[i]);
        let t2 = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22))
            .wrapping_add((a & b) | (c & (a | b)));
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    [a, b, c, d, e, f, g, h]
}

fn add(x: [u32; 8], y: [u32; 8]) -> [u32; 8] {
    std::array::from_fn(|i| x[i].wrapping_add(y[i]))
}

fn init(d: &[u8]) -> [u32; 8] {
    let mut w = vec![0u32; 14];
    w.push(u32::from_be_bytes([0, d[0], d[1], d[2]]));
    w.push(u32::from_be_bytes([d[3], d[4], d[5], d[6]]));
    for i in 16..30 {
        let mut v = SCHEDULE[i - 16];
        if i - 2 >= 14 {
            let x = s1(w[i - 2]);
            v = v.wrapping_add(if i == 16 { x ^ S1_ADJ } else { x });
        }
        if i - 7 >= 14 {
            v = v.wrapping_add(w[i - 7]);
        }
        if i - 15 >= 14 {
            let x = s0(w[i - 15]);
            v = v.wrapping_add(if i == 29 { x ^ S0_ADJ } else { x });
        }
        w.push(v);
    }
    w.push(
        s1(w[28])
            .wrapping_add(w[23])
            .wrapping_add(s0(w[15]))
            .wrapping_add(w[14])
            .wrapping_add(ADJ)
            .wrapping_sub(K[14]),
    );
    expand(&mut w, 31);
    add(INITIAL, rounds(STATE, &w, 14))
}

fn digest(data: &[u8]) -> [u8; 32] {
    let length = 57 + data.len() as i64;
    let mut p = data[7..].to_vec();
    p.push(0x80);
    p.extend(std::iter::repeat_n(
        0u8,
        (55 - length).rem_euclid(64) as usize,
    ));
    p.extend(((length * 8) as u64).to_be_bytes());
    let mut state = init(&data[..7]);
    for block in p.chunks(64) {
        let mut w: Vec<u32> = block
            .chunks(4)
            .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        expand(&mut w, 16);
        state = add(state, rounds(state, &w, 0));
    }
    let mut out = [0u8; 32];
    for (i, v) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn rol16(x: u32) -> u32 {
    x.rotate_left(16)
}

fn cs64(data: &[u8], dg: &[u8; 32]) -> (u32, u32) {
    let ka = u32::from_le_bytes([dg[0], dg[1], dg[2], dg[3]]) | 1;
    let kb = u32::from_le_bytes([dg[4], dg[5], dg[6], dg[7]]) | 1;
    let factors = [ka.wrapping_mul(CS64_FACTOR), kb.wrapping_mul(CS64_FACTOR)];
    let mut terms: Vec<u32> = CS64
        .iter()
        .enumerate()
        .map(|(i, (c, _))| c.wrapping_mul(factors[i % 2]))
        .collect();
    let mut offsets: Vec<u32> = CS64.iter().map(|(_, o)| *o).collect();
    let mut buf = vec![0u8];
    buf.extend_from_slice(data);
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let mut words: Vec<u32> = buf
        .chunks(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    if words.len() % 2 == 1 {
        words.push(0);
    }
    for (i, word) in words.iter().enumerate() {
        let even = i % 2 == 0;
        let mut term = word.wrapping_mul(if even { ka } else { kb });
        let mut off = rol16(*word).wrapping_mul(if even { 0xEF0569FB } else { 0xC31713DB });
        if i == 0 {
            term = term.wrapping_add(CS64_ADJ0.wrapping_mul(factors[0]));
            off = off.wrapping_add(CS64_ADJ1);
        }
        terms.push(term);
        offsets.push(off);
    }
    let (mut swap_acc, mut swap_last, mut state, mut acc) = (0u32, 0u32, 0u32, 0u32);
    for i in (0..terms.len()).step_by(2) {
        let (x, y) = (terms[i], terms[i + 1]);
        let q = rol16(offsets[i].wrapping_add(x)).wrapping_mul(0x76F50F34);
        swap_acc = swap_acc.wrapping_add(rol16(q).wrapping_mul(0xC3EFEA97).wrapping_add(q));
        let q = rol16(offsets[i + 1].wrapping_add(y)).wrapping_mul(0x1881CE3C);
        swap_last = rol16(q).wrapping_mul(0x35BD1EC9).wrapping_add(q);
        swap_acc = swap_acc.wrapping_add(swap_last);
        state = state.wrapping_mul(ka).wrapping_add(x);
        state = rol16(state).wrapping_mul(0xCF98B111);
        state = rol16(state).wrapping_mul(0x87085B9F);
        state = rol16(state).wrapping_mul(0x12CEB96D);
        state = rol16(state).wrapping_mul(0x257E1D83);
        acc = acc.wrapping_add(state);
        let mut t = state.wrapping_mul(kb).wrapping_add(y);
        t = rol16(t).wrapping_mul(0xA27416F5);
        t = rol16(t).wrapping_mul(0xD38396FF);
        state = rol16(rol16(t).wrapping_mul(0x7C932B89)).wrapping_mul(0xBFA49F69);
        acc = acc.wrapping_add(state);
    }
    (swap_last ^ state, swap_acc ^ acc)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

pub fn sec_ms_gec(unix: u64) -> String {
    let mut ticks = unix + WIN_EPOCH;
    ticks -= ticks % 300;
    let data = format!("{}{TOKEN}", ticks as u128 * 10_000_000);
    let dg = digest(data.as_bytes());
    let (a, b) = cs64(data.as_bytes(), &dg);
    let mut c = a.to_le_bytes().to_vec();
    c.extend(b.to_le_bytes());
    format!("{}-{}", hex(&c), hex(&dg))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn stamp() -> String {
    chrono::Utc::now()
        .format("%a %b %d %Y %H:%M:%S GMT+0000 (Coordinated Universal Time)")
        .to_string()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn fail(e: impl std::fmt::Display) -> AppError {
    AppError::msg(format!("edge-tts: {e}"))
}

type Socket = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

const TRIES: u32 = 4;

fn connect() -> AppResult<Socket> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let url = format!(
        "{WSS}?TrustedClientToken={TOKEN}&ConnectionId={id}&Sec-MS-GEC={}&Sec-MS-GEC-Version=2-{CHROMIUM}",
        sec_ms_gec(now())
    );
    let major = CHROMIUM.split('.').next().unwrap_or("143");
    let mut req = url.into_client_request().map_err(fail)?;
    let h = req.headers_mut();
    let ua = format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36 Edg/{major}.0.0.0");
    let muid = uuid::Uuid::new_v4().simple().to_string().to_uppercase();
    for (k, v) in [
        ("Pragma", "no-cache".to_string()),
        ("Cache-Control", "no-cache".to_string()),
        (
            "Origin",
            "chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold".to_string(),
        ),
        ("User-Agent", ua),
        ("Accept-Language", "en-US,en;q=0.9".to_string()),
        ("Cookie", format!("muid={muid};")),
    ] {
        h.insert(k, HeaderValue::from_str(&v).map_err(fail)?);
    }
    let (mut ws, _) = tungstenite::connect(req).map_err(fail)?;
    if let tungstenite::stream::MaybeTlsStream::Rustls(s) = ws.get_mut() {
        let _ = s.get_mut().set_read_timeout(Some(Duration::from_secs(30)));
    }
    ws.send(Message::Text(
        format!(
            "X-Timestamp:{}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":\"true\",\"wordBoundaryEnabled\":\"false\"}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}\r\n",
            stamp()
        )
        .into(),
    ))
    .map_err(fail)?;
    Ok(ws)
}

pub fn synth(voice: &str, text: &str, rate: &str) -> AppResult<Vec<u8>> {
    let mut last = None;
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1 << attempt));
        }
        let mut ws = match connect() {
            Ok(ws) => ws,
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        let r = turn(&mut ws, voice, text, rate);
        let _ = ws.close(None);
        let _ = ws.flush();
        match r {
            Ok(audio) => return Ok(audio),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| fail("no connection")))
}

fn turn(ws: &mut Socket, voice: &str, text: &str, rate: &str) -> AppResult<Vec<u8>> {
    let ssml = format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><voice name='{voice}'><prosody pitch='+0Hz' rate='{rate}' volume='+0%'>{}</prosody></voice></speak>",
        escape(text)
    );
    ws.send(Message::Text(
        format!(
            "X-RequestId:{}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{}Z\r\nPath:ssml\r\n\r\n{ssml}",
            uuid::Uuid::new_v4().simple(),
            stamp()
        )
        .into(),
    ))
    .map_err(fail)?;
    let mut audio = Vec::new();
    loop {
        match ws.read().map_err(fail)? {
            Message::Text(t) => {
                if t.contains("Path:turn.end") {
                    break;
                }
            }
            Message::Binary(b) => {
                if b.len() < 2 {
                    continue;
                }
                let n = u16::from_be_bytes([b[0], b[1]]) as usize;
                if b.len() < 2 + n {
                    continue;
                }
                let head = String::from_utf8_lossy(&b[2..2 + n]);
                if head.contains("Path:audio") {
                    audio.extend_from_slice(&b[2 + n..]);
                }
            }
            Message::Close(_) => return Err(fail("connection closed")),
            _ => {}
        }
    }
    if audio.is_empty() {
        return Err(fail("no audio received"));
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_matches_reference() {
        assert_eq!(
            sec_ms_gec(1765000000),
            "B538F7BBB3CD8361-E46801D7149FAB338E06D8EE425515989069F4E177D2D6E7B0E7B586BD9F1D86"
        );
        assert_eq!(
            sec_ms_gec(1700000123),
            "0919602B5750900A-EC9DD394F23CB5635CF62A0E8E24136DCD32B26D10C543B10082E482D7516397"
        );
    }

    #[test]
    #[ignore]
    fn speaks_many_lines() {
        let mut bad = Vec::new();
        for i in 0..30 {
            if let Err(e) = synth("vi-VN-HoaiMyNeural", &format!("Câu thử số {i}."), "+0%") {
                bad.push(format!("{i}: {e}"));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    #[ignore]
    fn speaks_vietnamese() {
        let mp3 = synth(
            "vi-VN-HoaiMyNeural",
            "Xin chào, đây là giọng đọc thử.",
            "+0%",
        )
        .unwrap();
        assert!(mp3.len() > 5000);
        std::fs::write(std::env::temp_dir().join("edge-rust.mp3"), mp3).unwrap();
    }
}
