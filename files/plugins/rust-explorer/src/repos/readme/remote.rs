//! Only a public browser address crosses the worker boundary.
use super::super::status;
use std::path::Path;

pub(crate) struct Site {
    pub label: &'static str,
    pub url: String,
}

fn web(raw: &str) -> Option<Site> {
    let raw = raw.split(['?', '#']).next()?;
    if raw.len() > 4096 || raw.contains('\\') || raw.chars().any(|c| c.is_control() || c.is_whitespace()) { return None; }
    let (scheme, address, path, keep_port) = if let Some((kind, rest)) = raw.split_once("://") {
        let (host, path) = rest.split_once('/')?;
        match kind {
            "http" | "https" => (kind, host, path, true),
            "ssh" | "git" => ("https", host, path, false),
            _ => return None,
        }
    } else {
        let (addr, path) = raw.split_once(':')?;
        if addr.contains('/') || !addr.contains('@') { return None; }
        ("https", addr, path.trim_start_matches('/'), false)
    };
    let address = address.rsplit('@').next()?;
    let (host, port) = address.split_once(':').unwrap_or((address, ""));
    let host = host.to_ascii_lowercase();
    // Their names for SSH through the port of the web.
    let host = match host.as_str() {
        "ssh.github.com" => "github.com".to_owned(),
        "altssh.gitlab.com" => "gitlab.com".to_owned(),
        "altssh.bitbucket.org" => "bitbucket.org".to_owned(),
        _ => host,
    };
    if !host.contains('.') || host.split('.').any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')) { return None; }
    let port = if !port.is_empty() && keep_port { format!(":{}", port.parse::<u16>().ok()?) } else { String::new() };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if path.split('/').any(|p| matches!(p, "" | "." | "..") || !p.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))) { return None; }
    let label = match host.as_str() {
        "github.com" | "www.github.com" => "GitHub",
        "gitlab.com" | "www.gitlab.com" => "GitLab",
        "bitbucket.org" | "www.bitbucket.org" => "Bitbucket",
        _ => "Web",
    };
    Some(Site { label, url: format!("{scheme}://{host}{port}/{path}") })
}

fn choose(data: &str, branch: &str) -> Option<Site> {
    let current = format!("branch.{branch}.remote");
    let entries = || data.split('\0').filter_map(|s| s.split_once('\n'));
    let name = entries().filter(|(k, _)| *k == current).map(|(_, v)| v).next_back();
    let mut origin = None;
    let mut unique = None;
    let mut several = false;
    for (key, value) in entries() {
        let Some(remote) = key.strip_prefix("remote.").and_then(|k| k.strip_suffix(".url")) else { continue };
        if name == Some(remote) { return web(value); }
        if remote == "origin" && origin.is_none() { origin = Some(value); }
        if let Some((first, _)) = unique { several |= remote != first; }
        else { unique = Some((remote, value)); }
    }
    web(origin.or_else(|| unique.filter(|_| !several).map(|(_, value)| value))?)
}

pub(super) fn read(root: &Path, branch: &str, stop: &dyn Fn() -> bool) -> Option<Site> {
    let (data, _) = status::run(&status::executable()?, root,
        &["config", "--local", "--no-includes", "-z", "--get-regexp", r"^(remote\..*\.url|branch\..*\.remote)$"], stop)?;
    choose(std::str::from_utf8(&data).ok()?, branch)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_public_page() {
        for raw in ["https://ada:token@github.com/a/p.git?key=secret", "git@github.com:a/p.git",
            "ssh://git@github.com:2222/a/p.git", "ssh://git@ssh.github.com:443/a/p.git", "git://github.com/a/p.git", "https://token@github.com/a/p/#token"] {
            let site = web(raw).unwrap();
            assert_eq!((site.label, site.url.as_str()), ("GitHub", "https://github.com/a/p"));
        }
        for raw in ["git@alias:a/p.git", "ssh://server/a", "file:///C:/repo", "C:/foo", "//x.y/p", r"\\x.y\p", "/path", ""] {
            assert!(web(raw).is_none());
        }
        let data = "remote.a.url\nhttps://gitlab.com/u/r.git\0remote.origin.url\ngit@bitbucket.org:g/p.git\0branch.topic.remote\na\0";
        assert_eq!(choose(data, "topic").unwrap().label, "GitLab");
        assert_eq!(choose(data, "main").unwrap().label, "Bitbucket");
        assert!(choose("", "main").is_none());
        assert_eq!(choose("remote.solo.url\ngit@example.org:u/r.git\0", "x").unwrap().label, "Web");
        assert!(choose(&data.replace("origin", "b"), "main").is_none());
    }
}
