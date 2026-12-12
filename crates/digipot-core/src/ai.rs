//! Optional local language model (Ollama `/api/generate`). Plain HTTP/1.1 over
//! `std::net`, no extra crates. Only loopback hosts are accepted: the request
//! leaves this computer only if the user runs a proxy on purpose, no API keys
//! exist anywhere, and the answer is shown as text — never executed.

use crate::{Error, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_MODEL: &str = "llama3.2";

/// System prompt: the model gets context, not authority.
pub const PREAMBLE: &str = "Ты помогаешь инженеру с цифровым потенциометром Microchip MCP4161 на плате DIGI POT click. \
Ниже снимок состояния приложения DigiPot Studio. Отвечай по-русски, кратко. Для каждой рекомендации укажи основание, \
риск, ожидаемый эффект, как проверить и как откатить. Не предлагай запись EEPROM без необходимости: ресурс ~1 млн циклов.";

/// (host, port) of an `http://host[:port]` URL, loopback only.
pub fn parse_url(url: &str) -> Result<(String, u16)> {
    let rest = url
        .trim()
        .strip_prefix("http://")
        .ok_or_else(|| Error::Invalid("адрес модели: только http://, например http://127.0.0.1:11434".into()))?;
    let hostport = rest.split('/').next().unwrap_or("");
    let (host, port) = if let Some(h) = hostport.strip_prefix('[') {
        let (h, p) = h.split_once(']').ok_or_else(|| Error::Invalid("адрес модели: неверный IPv6".into()))?;
        (h.to_string(), p.strip_prefix(':').unwrap_or("11434").to_string())
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.to_string()),
            None => (hostport.to_string(), "11434".to_string()),
        }
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(Error::Invalid(format!(
            "адрес модели {}: разрешена только локальная модель на этом компьютере (127.0.0.1, localhost, ::1)",
            host
        )));
    }
    let port: u16 = port.parse().map_err(|_| Error::Invalid(format!("адрес модели: порт {}", port)))?;
    Ok((host, port))
}

fn decode_chunked(mut b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    loop {
        let Some(nl) = b.windows(2).position(|w| w == b"\r\n") else { break };
        let size = std::str::from_utf8(&b[..nl])
            .ok()
            .and_then(|s| usize::from_str_radix(s.split(';').next().unwrap_or("").trim(), 16).ok())
            .unwrap_or(0);
        b = &b[nl + 2..];
        if size == 0 || b.len() < size {
            break;
        }
        out.extend_from_slice(&b[..size]);
        b = &b[(size + 2).min(b.len())..];
    }
    out
}

/// POST `body` to `path` and return the parsed JSON response.
fn post(url: &str, path: &str, body: &Value, timeout: Duration) -> Result<Value> {
    let (host, port) = parse_url(url)?;
    let addr = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| Error::Link(format!("модель {}: {}", url, e)))?
        .next()
        .ok_or_else(|| Error::Link(format!("модель {}: адрес не найден", url)))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| Error::Link(format!("модель {} недоступна: {} — запущен ли Ollama?", url, e)))?;
    s.set_read_timeout(Some(timeout)).ok();
    s.set_write_timeout(Some(Duration::from_secs(10))).ok();
    let payload = body.to_string();
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        path,
        host,
        port,
        payload.len(),
        payload
    );
    s.write_all(req.as_bytes()).map_err(|e| Error::Link(format!("модель: {}", e)))?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).map_err(|e| Error::Link(format!("модель не ответила: {}", e)))?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| Error::Link("модель: ответ без заголовков HTTP".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let status = head.split_whitespace().nth(1).unwrap_or("").to_string();
    let body = &raw[split + 4..];
    let body = if head.contains("transfer-encoding: chunked") { decode_chunked(body) } else { body.to_vec() };
    let v: Value = serde_json::from_slice(&body)
        .map_err(|e| Error::Link(format!("модель: ответ не JSON ({}), HTTP {}", e, status)))?;
    if !status.starts_with('2') {
        let msg = v["error"].as_str().unwrap_or("ошибка").to_string();
        return Err(Error::Link(format!("модель: HTTP {} — {}", status, msg)));
    }
    Ok(v)
}

/// Ask the local model. `prompt` is the user's edited snapshot and question.
pub fn ask(url: &str, model: &str, prompt: &str) -> Result<String> {
    let model = if model.trim().is_empty() { DEFAULT_MODEL } else { model.trim() };
    let body = json!({ "model": model, "system": PREAMBLE, "prompt": prompt, "stream": false });
    let v = post(url, "/api/generate", &body, Duration::from_secs(180))?;
    v["response"]
        .as_str()
        .map(|s| s.trim().to_string())
        .ok_or_else(|| Error::Link("модель: в ответе нет поля response".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A fake Ollama that answers one request with `reply` and returns what it got.
    fn fake(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut buf = vec![0u8; 65536];
            let mut got = vec![];
            // read headers + body by Content-Length
            loop {
                let n = c.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let t = String::from_utf8_lossy(&got).to_string();
                if let Some(i) = t.find("\r\n\r\n") {
                    let len: usize = t
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase().strip_prefix("content-length:").map(|x| x.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if got.len() >= i + 4 + len {
                        break;
                    }
                }
            }
            c.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&got).to_string()
        });
        (url, h)
    }

    #[test]
    fn asks_a_fake_ollama() {
        let body = "{\"model\":\"m\",\"response\":\" Проверьте CS. \",\"done\":true}";
        let reply: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .into_boxed_str(),
        );
        let (url, h) = fake(reply);
        let a = ask(&url, "m", "снимок").unwrap();
        assert_eq!(a, "Проверьте CS.");
        let req = h.join().unwrap();
        assert!(req.starts_with("POST /api/generate HTTP/1.1"));
        assert!(req.contains("\"stream\":false"));
        assert!(req.contains("снимок"));
        assert!(!req.to_lowercase().contains("authorization"), "no keys are ever sent");
    }

    #[test]
    fn chunked_and_errors() {
        let reply = "HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\n\r\n1b\r\n{\"error\":\"model not found\"}\r\n0\r\n\r\n";
        let (url, h) = fake(reply);
        let e = ask(&url, "nope", "x").unwrap_err().to_string();
        assert!(e.contains("404") && e.contains("model not found"), "{}", e);
        h.join().unwrap();
    }

    #[test]
    fn only_loopback() {
        assert!(parse_url("http://127.0.0.1:11434").is_ok());
        assert!(parse_url("http://localhost").is_ok());
        assert!(parse_url("http://[::1]:8080/x").is_ok());
        assert!(parse_url("http://192.168.1.5:11434").is_err());
        assert!(parse_url("https://api.example.com").is_err());
        assert!(parse_url("http://example.com").is_err());
    }
}
