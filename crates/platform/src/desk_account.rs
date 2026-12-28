//! Only the account worker may open the vault or talk to the providers.
//! Errors crossing back to the desktop are fixed strings, never HTTP bodies or tokens.
use crate::{util, web::Handle};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use smooth_core::{
    store,
    widgets::{
        feed::{self, Answer, INVALID},
        Row, Service,
    },
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::{w, HSTRING},
    Win32::{Foundation::*, Networking::WinHttp::*, Security::Cryptography::*},
};

const NETWORK: &str = "Connection failed";
const EXPIRED: &str = "Link the account again";
const CONFIG: &str = "OAuth client not configured";
const VAULT: &str = "Windows could not access the credentials";
const CANCEL: &str = "Cancelled";
fn check(cancel: &AtomicBool) -> Answer<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCEL)
    } else {
        Ok(())
    }
}
fn random() -> Answer<String> {
    let mut bytes = [0; 32];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok().map_err(|_| VAULT)? }
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn protect(bytes: &[u8], seal: bool) -> Answer<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > 128 * 1024 {
        return Err(VAULT);
    }
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as _ };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
        .map_err(|_| VAULT)?;
        let b = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = b.to_vec();
        b.fill(0);
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(result)
    }
}
fn file(id: u32) -> std::path::PathBuf {
    util::data_dir().join("accounts").join(format!("{id}.dpapi"))
}
pub fn forget(id: u32) -> Answer<()> {
    match std::fs::remove_file(file(id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(VAULT),
    }
}

fn request(host: &str, path: &str, token: &str, body: &str, cancel: &AtomicBool) -> Answer<Value> {
    check(cancel)?;
    if token.bytes().any(|b| !b.is_ascii_graphic()) {
        return Err(INVALID);
    }
    let mut headers = "Accept: application/json\r\n".to_string();
    if !token.is_empty() {
        headers.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if host == "graph.microsoft.com" {
        headers.push_str("Prefer: outlook.body-content-type=\"text\", outlook.timezone=\"UTC\"\r\n");
    }
    if !body.is_empty() {
        headers.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
    }
    let headers: Vec<_> = headers.encode_utf16().collect();
    let mut data = vec![];
    let mut status = 0u32;
    let mut send = || -> windows::core::Result<()> {
        unsafe {
            let s = Handle::new(WinHttpOpen(w!("Shellite Desktop"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(s.0, 4000, 5000, 5000, 10000)?;
            let c = Handle::new(WinHttpConnect(s.0, &HSTRING::from(host), 443, 0))?;
            let method = if body.is_empty() { w!("GET") } else { w!("POST") };
            let r = Handle::new(WinHttpOpenRequest(c.0, method, &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
            let flags = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&flags.to_ne_bytes()))?;
            WinHttpSendRequest(r.0, Some(&headers), (!body.is_empty()).then_some(body.as_ptr().cast()), body.len() as u32, body.len() as u32, 0)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut 4, std::ptr::null_mut())?;
            let mut chunk = [0u8; 16384];
            while !cancel.load(Ordering::Acquire) && data.len() < 8 << 20 {
                let mut n = 0;
                WinHttpReadData(r.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n)?;
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&chunk[..n as usize]);
            }
        }
        Ok(())
    };
    (send)().map_err(|_| NETWORK)?;
    check(cancel)?;
    match status {
        200 => serde_json::from_slice(&data).map_err(|_| INVALID),
        400 | 401 => Err(EXPIRED),
        403 => Err("Permission denied"),
        _ => Err(NETWORK),
    }
}
fn form(pairs: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}
fn field<'a>(v: &'a Value, k: &str) -> Answer<&'a str> {
    v[k].as_str().filter(|s| !s.is_empty()).ok_or(EXPIRED)
}
fn client(s: Service) -> Answer<String> {
    let key = match s {
        Service::GitHub => "SHELLITE_GITHUB_CLIENT_ID",
        _ if s.google() => "SHELLITE_GOOGLE_CLIENT_ID",
        _ => "SHELLITE_MICROSOFT_CLIENT_ID",
    };
    std::env::var(key).ok().filter(|s| !s.is_empty()).ok_or(CONFIG)
}

fn authorize(s: Service, id: &str, cancel: &AtomicBool) -> Answer<(String, String, String)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| NETWORK)?;
    listener.set_nonblocking(true).map_err(|_| NETWORK)?;
    let redirect = format!("http://{}/", listener.local_addr().map_err(|_| NETWORK)?);
    let state = random()?;
    let verifier = random()?;
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, verifier.as_bytes(), &mut hash).ok().map_err(|_| VAULT)? }
    let challenge = URL_SAFE_NO_PAD.encode(hash);
    let mut args =
        vec![("client_id", id), ("response_type", "code"), ("scope", s.scope()), ("redirect_uri", &redirect), ("state", &state), ("code_challenge", &challenge), ("code_challenge_method", "S256")];
    let auth = if s.google() {
        args.extend([("access_type", "offline"), ("prompt", "select_account consent")]);
        "https://accounts.google.com/o/oauth2/v2/auth"
    } else {
        args.push(("prompt", "select_account"));
        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
    };
    check(cancel)?;
    if !util::open(&format!("{auth}?{}", form(&args))) {
        return Err(NETWORK);
    }
    let until = Instant::now() + Duration::from_secs(180);
    while Instant::now() < until {
        check(cancel)?;
        let (mut stream, _) = match listener.accept() {
            Ok(a) => a,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            _ => return Err(NETWORK),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut bytes = [0; 16384];
        let mut len = 0;
        while len < bytes.len() && !bytes[..len].contains(&b'\n') && Instant::now() < until {
            check(cancel)?;
            let Ok(n) = stream.read(&mut bytes[len..]) else { break };
            if n == 0 {
                break;
            }
            len += n;
        }
        let line = std::str::from_utf8(&bytes[..len]).unwrap_or("");
        let target = line.strip_prefix("GET ").and_then(|l| l.split_once(" HTTP/")).map(|x| x.0).unwrap_or("");
        let code = feed::callback(target, &state);
        let _ =
            stream.write_all(b"HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nShellite - Return to the desktop.");
        if let Some(code) = code {
            return Ok((redirect, verifier, code));
        }
        if target.starts_with("/?") && target.contains("error=") {
            return Err(EXPIRED);
        }
    }
    Err(EXPIRED)
}
fn device(id: &str, cancel: &AtomicBool, notify: impl FnOnce(String)) -> Answer<Value> {
    let host = "github.com";
    let v = request(host, "/login/device/code", "", &form(&[("client_id", id)]), cancel)?;
    let code = field(&v, "user_code")?;
    let body = form(&[("client_id", id), ("device_code", field(&v, "device_code")?), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]);
    notify(code.into());
    if !util::open("https://github.com/login/device") {
        return Err(NETWORK);
    }
    let mut delay = v["interval"].as_u64().unwrap_or(5).clamp(5, 60);
    let until = Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(900).min(900));
    while Instant::now() < until {
        for _ in 0..delay * 5 {
            check(cancel)?;
            std::thread::sleep(Duration::from_millis(200))
        }
        let token = request(host, "/login/oauth/access_token", "", &body, cancel)?;
        match token["error"].as_str() {
            Some("authorization_pending") => continue,
            Some("slow_down") => delay += 5,
            Some(_) => return Err(EXPIRED),
            None => return Ok(token),
        }
    }
    Err(EXPIRED)
}
fn exchange(s: Service, id: &str, refresh: Option<&str>, cancel: &AtomicBool) -> Answer<Value> {
    let mut args = vec![("client_id", id)];
    let secret;
    let (host, path) = if s.google() {
        secret = std::env::var("SHELLITE_GOOGLE_CLIENT_SECRET").map_err(|_| CONFIG)?;
        args.push(("client_secret", &secret));
        ("oauth2.googleapis.com", "/token")
    } else {
        ("login.microsoftonline.com", "/common/oauth2/v2.0/token")
    };
    let login;
    if let Some(old) = refresh {
        args.extend([("grant_type", "refresh_token"), ("refresh_token", old)]);
    } else {
        login = authorize(s, id, cancel)?;
        args.extend([("grant_type", "authorization_code"), ("redirect_uri", &login.0), ("code_verifier", &login.1), ("code", &login.2)]);
    }
    request(host, path, "", &form(&args), cancel)
}

pub fn load(id: u32, s: Service, reviews: bool, link: bool, cancel: &AtomicBool, notify: impl FnOnce(String), linked: impl FnOnce()) -> Answer<Vec<Row>> {
    let client = client(s)?;
    let path = file(id);
    let mut vault: Value = if link { Value::Null } else { serde_json::from_slice(&protect(&std::fs::read(&path).map_err(|_| EXPIRED)?, false)?).map_err(|_| VAULT)? };
    if !link && (vault["client"] != client || vault["provider"] != s.provider() || vault["id"] != id) {
        return Err(EXPIRED);
    }
    if link || vault["expires"].as_i64().unwrap_or_default() <= util::now() + 90 {
        let old = vault["refresh"].as_str();
        let token = if s == Service::GitHub {
            if !link {
                return Err(EXPIRED);
            }
            device(&client, cancel, notify)?
        } else {
            exchange(s, &client, if link { None } else { Some(old.ok_or(EXPIRED)?) }, cancel)?
        };
        let access = field(&token, "access_token")?;
        let expires = util::now() + token["expires_in"].as_i64().unwrap_or(365 * 86400).clamp(0, 365 * 86400);
        vault = json!({"id":id,"provider":s.provider(),"client":client,"access":access,"expires":expires,"refresh":token["refresh_token"].as_str().or(old)});
        check(cancel)?;
        store::write_atomic(&path, &protect(vault.to_string().as_bytes(), true)?).map_err(|_| VAULT)?;
        if link {
            linked();
        }
    }
    let bearer = field(&vault, "access")?;
    feed::read(s, reviews, util::now(), |host, path| request(host, path, bearer, "", cancel))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_user_roundtrip() {
        let plain = b"shellite-fixture-only";
        let encrypted = protect(plain, true).unwrap();
        assert!(!encrypted.windows(plain.len()).any(|p| p == plain));
        assert_eq!(protect(&encrypted, false).unwrap(), plain);
    }
    #[test]
    fn closed_panels_do_not_issue_requests() {
        assert_eq!(request("invalid.example", "/", "", "", &AtomicBool::new(true)), Err(CANCEL));
    }
}
