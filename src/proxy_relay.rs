//! Локальный HTTP/SOCKS5-релей для прокси с логином и паролем.
//!
//! Chromium (окно Antigravity) не принимает `user:pass@host:port` во флаге
//! `--proxy-server`. Для таких прокси релей открывает локальный порт
//! `127.0.0.1:<port>` без авторизации и прозрачно подставляет логин/пароль
//! на пути к вышестоящему HTTP или SOCKS5 прокси. Прокси без логина (например,
//! Throne `127.0.0.1:2080`) релей не используют и передаются напрямую.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use url::Url;

static RELAYS: OnceLock<Mutex<HashMap<String, u16>>> = OnceLock::new();

#[derive(Debug, Clone)]
struct UpstreamConfig {
    kind: UpstreamKind,
    addr: String,
    user: String,
    pass: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpstreamKind {
    Http,
    Socks5,
}

fn parse_upstream(upstream_url: &str) -> Result<UpstreamConfig, String> {
    let url = Url::parse(upstream_url)
        .map_err(|e| format!("Некорректный адрес прокси для релея: {e}"))?;
    let kind = match url.scheme().to_ascii_lowercase().as_str() {
        "http" => UpstreamKind::Http,
        "https" => {
            return Err(
                "HTTPS-прокси (TLS) не поддерживается локальным релеем; используйте http:// или socks5://"
                    .to_string(),
            );
        }
        "socks5" | "socks5h" => UpstreamKind::Socks5,
        other => return Err(format!("Неподдерживаемый протокол для релея: {other}")),
    };
    let host = url
        .host_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Не указан хост прокси".to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "Не указан порт прокси".to_string())?;
    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok(UpstreamConfig {
        kind,
        addr,
        user: percent_decode(url.username()),
        pass: percent_decode(url.password().unwrap_or("")),
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Возвращает локальный HTTP-прокси `http://127.0.0.1:<port>` для `upstream_url`.
/// Для каждого уникального `upstream_url` держит один переиспользуемый слушатель.
pub fn ensure_local_relay(upstream_url: &str) -> Result<String, String> {
    let cfg = parse_upstream(upstream_url)?;
    let map = RELAYS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().map_err(|_| "Relay lock poisoned".to_string())?;
    if let Some(&port) = guard.get(upstream_url) {
        return Ok(format!("http://127.0.0.1:{port}"));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Не удалось открыть локальный порт прокси-релея: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Ошибка local_addr релея: {e}"))?
        .port();

    std::thread::Builder::new()
        .name(format!("proxy-relay-{port}"))
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { continue };
                let cfg_clone = cfg.clone();
                std::thread::spawn(move || {
                    let _ = handle_client(stream, &cfg_clone);
                });
            }
        })
        .map_err(|e| format!("Не удалось запустить поток прокси-релея: {e}"))?;

    guard.insert(upstream_url.to_string(), port);
    Ok(format!("http://127.0.0.1:{port}"))
}

fn connect_upstream(addr: &str) -> Result<TcpStream, String> {
    let addrs: Vec<_> = addr
        .to_socket_addrs()
        .map_err(|e| format!("Ошибка DNS прокси {addr}: {e}"))?
        .collect();
    let mut last_err = String::new();
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(10)) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("Не удалось подключиться к прокси {addr}: {last_err}"))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn handle_client(mut client: TcpStream, cfg: &UpstreamConfig) -> Result<(), String> {
    let _ = client.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= 64 * 1024 {
            return Err("Заголовок HTTP-запроса превышает 64 КБ".to_string());
        }
        let n = client
            .read(&mut chunk)
            .map_err(|e| format!("Ошибка чтения клиента: {e}"))?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let _ = client.set_read_timeout(None);

    let header_bytes = &buf[..header_end];
    let extra_body = &buf[header_end..];
    let header_str = String::from_utf8_lossy(header_bytes);

    match cfg.kind {
        UpstreamKind::Http => handle_http_upstream(client, &header_str, extra_body, cfg),
        UpstreamKind::Socks5 => handle_socks5_upstream(client, &header_str, extra_body, cfg),
    }
}

fn handle_http_upstream(
    client: TcpStream,
    header_str: &str,
    extra_body: &[u8],
    cfg: &UpstreamConfig,
) -> Result<(), String> {
    let mut upstream = connect_upstream(&cfg.addr)?;

    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let is_connect = request_line
        .split_whitespace()
        .next()
        .is_some_and(|m| m.eq_ignore_ascii_case("CONNECT"));
    let mut rebuilt = String::with_capacity(header_str.len() + 128);
    rebuilt.push_str(request_line);
    rebuilt.push_str("\r\n");

    for line in lines {
        if line.is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("proxy-authorization:") {
            continue;
        }
        if !is_connect && (lower.starts_with("connection:") || lower.starts_with("proxy-connection:")) {
            continue;
        }
        rebuilt.push_str(line);
        rebuilt.push_str("\r\n");
    }

    if !is_connect {
        rebuilt.push_str("Connection: close\r\n");
    }
    if !cfg.user.is_empty() || !cfg.pass.is_empty() {
        let token = BASE64.encode(format!("{}:{}", cfg.user, cfg.pass));
        rebuilt.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    rebuilt.push_str("\r\n");

    upstream
        .write_all(rebuilt.as_bytes())
        .map_err(|e| format!("Ошибка отправки заголовка в прокси: {e}"))?;
    if !extra_body.is_empty() {
        upstream
            .write_all(extra_body)
            .map_err(|e| format!("Ошибка отправки тела в прокси: {e}"))?;
    }

    tunnel_bidirectional(client, upstream);
    Ok(())
}

fn parse_target_host_port(request_line: &str, header_str: &str) -> Result<(String, u16, bool, String), String> {
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("HTTP/1.1");

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = split_host_port(target, 443)?;
        return Ok((host, port, true, String::new()));
    }

    if let Ok(url) = Url::parse(target) {
        let host = url
            .host_str()
            .ok_or_else(|| "Не удалось определить хост запроса".to_string())?
            .to_string();
        let port = url.port_or_known_default().unwrap_or(80);
        let mut path = url.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(q) = url.query() {
            path.push('?');
            path.push_str(q);
        }
        let new_line = format!("{method} {path} {version}");
        return Ok((host, port, false, new_line));
    }

    // Fallback via Host header
    for line in header_str.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("host") {
                let (host, port) = split_host_port(v.trim(), 80)?;
                return Ok((host, port, false, request_line.to_string()));
            }
        }
    }
    Err("Не удалось определить целевой хост для SOCKS5".to_string())
}

fn split_host_port(raw: &str, default_port: u16) -> Result<(String, u16), String> {
    if raw.starts_with('[') {
        if let Some(end) = raw.find(']') {
            let host = raw[1..end].to_string();
            let rest = &raw[end + 1..];
            let port = rest
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(default_port);
            return Ok((host, port));
        }
    }
    if let Some((h, p)) = raw.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Ok((h.to_string(), port));
        }
    }
    if raw.is_empty() {
        return Err("Пустой адрес цели".to_string());
    }
    Ok((raw.to_string(), default_port))
}

fn handle_socks5_upstream(
    mut client: TcpStream,
    header_str: &str,
    extra_body: &[u8],
    cfg: &UpstreamConfig,
) -> Result<(), String> {
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let (host, port, is_connect, rewritten_first_line) =
        parse_target_host_port(request_line, header_str)?;

    let mut upstream = connect_upstream(&cfg.addr)?;
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(15)));

    let has_auth = !cfg.user.is_empty() || !cfg.pass.is_empty();
    if has_auth {
        upstream
            .write_all(&[0x05, 0x02, 0x00, 0x02])
            .map_err(|e| e.to_string())?;
    } else {
        upstream
            .write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| e.to_string())?;
    }

    let mut method_resp = [0u8; 2];
    upstream
        .read_exact(&mut method_resp)
        .map_err(|e| format!("SOCKS5 handshake error: {e}"))?;
    if method_resp[0] != 0x05 {
        return Err("Прокси не ответил по протоколу SOCKS5".to_string());
    }

    match method_resp[1] {
        0x00 => {}
        0x02 => {
            if !has_auth {
                return Err("SOCKS5 требует логин и пароль".to_string());
            }
            let u = cfg.user.as_bytes();
            let p = cfg.pass.as_bytes();
            if u.len() > 255 || p.len() > 255 {
                return Err("Логин или пароль длиннее 255 байт".to_string());
            }
            let mut auth_pkt = Vec::with_capacity(3 + u.len() + p.len());
            auth_pkt.push(0x01);
            auth_pkt.push(u.len() as u8);
            auth_pkt.extend_from_slice(u);
            auth_pkt.push(p.len() as u8);
            auth_pkt.extend_from_slice(p);
            upstream.write_all(&auth_pkt).map_err(|e| e.to_string())?;

            let mut auth_resp = [0u8; 2];
            upstream
                .read_exact(&mut auth_resp)
                .map_err(|e| format!("SOCKS5 auth read error: {e}"))?;
            if auth_resp[1] != 0x00 {
                return Err("SOCKS5 отклонил логин/пароль".to_string());
            }
        }
        _ => return Err("SOCKS5 не принял метод авторизации".to_string()),
    }

    let host_bytes = host.as_bytes();
    if host_bytes.len() > 255 {
        return Err("Имя хоста длиннее 255 байт".to_string());
    }
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&port.to_be_bytes());
    upstream.write_all(&req).map_err(|e| e.to_string())?;

    let mut rep_hdr = [0u8; 4];
    upstream
        .read_exact(&mut rep_hdr)
        .map_err(|e| format!("SOCKS5 connect read error: {e}"))?;
    if rep_hdr[1] != 0x00 {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
        return Err(format!("SOCKS5 connect error code {}", rep_hdr[1]));
    }
    match rep_hdr[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            upstream.read_exact(&mut skip).map_err(|e| e.to_string())?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            upstream.read_exact(&mut len).map_err(|e| e.to_string())?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            upstream.read_exact(&mut skip).map_err(|e| e.to_string())?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            upstream.read_exact(&mut skip).map_err(|e| e.to_string())?;
        }
        _ => return Err("Неизвестный тип адреса SOCKS5".to_string()),
    }
    let _ = upstream.set_read_timeout(None);

    if is_connect {
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .map_err(|e| e.to_string())?;
    } else {
        let mut rebuilt = String::with_capacity(header_str.len());
        rebuilt.push_str(&rewritten_first_line);
        rebuilt.push_str("\r\n");
        for line in header_str.split("\r\n").skip(1) {
            if line.is_empty() {
                break;
            }
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("proxy-connection:") || lower.starts_with("proxy-authorization:") {
                continue;
            }
            rebuilt.push_str(line);
            rebuilt.push_str("\r\n");
        }
        rebuilt.push_str("\r\n");
        upstream
            .write_all(rebuilt.as_bytes())
            .map_err(|e| e.to_string())?;
        if !extra_body.is_empty() {
            upstream.write_all(extra_body).map_err(|e| e.to_string())?;
        }
    }

    tunnel_bidirectional(client, upstream);
    Ok(())
}

fn tunnel_bidirectional(a: TcpStream, b: TcpStream) {
    let Ok(mut a_read) = a.try_clone() else { return };
    let Ok(mut b_write) = b.try_clone() else { return };
    let mut b_read = b;
    let mut a_write = a;

    let t1 = std::thread::spawn(move || {
        let _ = std::io::copy(&mut a_read, &mut b_write);
        let _ = b_write.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut b_read, &mut a_write);
    let _ = a_write.shutdown(Shutdown::Write);
    let _ = t1.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_relay_injects_proxy_auth_on_connect() {
        let mock_upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let up_port = mock_upstream.local_addr().unwrap().port();

        let srv = std::thread::spawn(move || {
            let (mut sock, _) = mock_upstream.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut buf = [0u8; 1024];
            let n = sock.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let expected = format!("Proxy-Authorization: Basic {}", BASE64.encode("alice:s3cr3t"));
            assert!(req.contains("CONNECT example.com:443 HTTP/1.1"), "req={req}");
            assert!(req.contains(&expected), "missing auth header in: {req}");

            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            let mut ping = [0u8; 4];
            sock.read_exact(&mut ping).unwrap();
            assert_eq!(&ping, b"PING");
            sock.write_all(b"PONG").unwrap();
        });

        let upstream_url = format!("http://alice:s3cr3t@127.0.0.1:{up_port}");
        let local_proxy = ensure_local_relay(&upstream_url).unwrap();
        let local_addr = local_proxy.trim_start_matches("http://");

        let mut cli = TcpStream::connect(local_addr).unwrap();
        cli.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        cli.write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
            .unwrap();

        let mut resp_buf = [0u8; 128];
        let mut total = 0;
        while total < resp_buf.len() {
            let n = cli.read(&mut resp_buf[total..]).unwrap();
            if n == 0 {
                break;
            }
            total += n;
            if find_header_end(&resp_buf[..total]).is_some() {
                break;
            }
        }
        let resp_str = String::from_utf8_lossy(&resp_buf[..total]);
        assert!(resp_str.starts_with("HTTP/1.1 200 Connection Established"));

        cli.write_all(b"PING").unwrap();
        let mut pong = [0u8; 4];
        cli.read_exact(&mut pong).unwrap();
        assert_eq!(&pong, b"PONG");

        srv.join().unwrap();
    }

    #[test]
    fn rejects_https_upstream_in_relay() {
        let err = ensure_local_relay("https://alice:s3cr3t@127.0.0.1:8443").unwrap_err();
        assert!(err.contains("HTTPS-прокси"), "unexpected err: {err}");
    }
}
