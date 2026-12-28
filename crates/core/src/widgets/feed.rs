//! Provider responses become plain text. No HTML, remote images or provider-supplied navigation.
use super::{Row, Service};
use crate::date::{self, Date};
use base64::{
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::Value;

pub type Answer<T> = Result<T, &'static str>;
pub const INVALID: &str = "Unexpected response";
fn str_at<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or_default()
}
fn list(v: &Value) -> Answer<&[Value]> {
    v.as_array().map(|a| &a[..a.len().min(4)]).ok_or(INVALID)
}
fn plain(v: &Value) -> Option<String> {
    if v["mimeType"] == "text/plain" && v["filename"].as_str().unwrap_or("").is_empty() {
        let data = str_at(v, "/body/data");
        if !data.is_empty() {
            let bytes = URL_SAFE.decode(data).or_else(|_| URL_SAFE_NO_PAD.decode(data)).ok()?;
            return Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    v["parts"].as_array()?.iter().find_map(plain)
}
fn gmail(v: Value) -> Row {
    let header = |name: &str| v["payload"]["headers"].as_array().and_then(|a| a.iter().find(|h| str_at(h, "/name").eq_ignore_ascii_case(name))).map(|h| str_at(h, "/value")).unwrap_or("");
    Row {
        title: header("From").into(),
        subtitle: header("Subject").into(),
        time: header("Date").split_whitespace().find(|x| x.contains(':')).unwrap_or("").chars().take(5).collect(),
        body: plain(&v["payload"]).unwrap_or_else(|| format!("{}…", str_at(&v, "/snippet"))),
        url: None,
    }
}
fn stamp(t: i64) -> String {
    let m = date::minutes(t);
    format!("{}T{:02}:{:02}:{:02}Z", Date::of(t).key(), m / 60, m % 60, t % 60)
}
fn github(v: &Value, review: bool) -> Answer<Row> {
    let repo = if review { str_at(v, "/repository_url").strip_prefix("https://api.github.com/repos/").ok_or(INVALID)? } else { str_at(v, "/full_name") };
    let (owner, name) = repo.split_once('/').ok_or(INVALID)?;
    for segment in [owner, name] {
        if matches!(segment, "" | "." | "..") || !segment.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
            return Err(INVALID);
        }
    }
    let mut url = format!("https://github.com/{repo}");
    if review {
        url.push_str(&format!("/pull/{}", v["number"].as_u64().ok_or(INVALID)?));
    }
    Ok(Row {
        title: if review { str_at(v, "/title") } else { repo }.into(),
        subtitle: if review { repo } else { str_at(v, "/description") }.into(),
        time: str_at(v, "/language").into(),
        body: str_at(v, if review { "/body" } else { "/description" }).into(),
        url: Some(url),
    })
}
pub fn read(s: Service, reviews: bool, now: i64, mut get: impl FnMut(&str, &str) -> Answer<Value>) -> Answer<Vec<Row>> {
    use Service::*;
    let graph = "graph.microsoft.com";
    match s {
        GitHub => {
            let path = if reviews { "/search/issues?q=is%3Apr%20is%3Aopen%20review-requested%3A%40me&per_page=4" } else { "/user/repos?sort=pushed&per_page=4" };
            let v = get("api.github.com", path)?;
            list(if reviews { &v["items"] } else { &v })?.iter().map(|item| github(item, reviews)).collect()
        }
        Gmail => {
            let host = "gmail.googleapis.com";
            let v = get(host, "/gmail/v1/users/me/messages?labelIds=INBOX&maxResults=4")?;
            if v["resultSizeEstimate"] == 0 && v["messages"].is_null() {
                return Ok(vec![]);
            }
            list(&v["messages"])?
                .iter()
                .map(|m| {
                    let id = str_at(m, "/id");
                    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                        return Err(INVALID);
                    }
                    Ok(gmail(get(host, &format!("/gmail/v1/users/me/messages/{id}?format=full"))?))
                })
                .collect()
        }
        Outlook => {
            let v = get(graph, "/v1.0/me/mailFolders/inbox/messages?$top=4&$orderby=receivedDateTime%20desc&$select=from,subject,receivedDateTime,body")?;
            Ok(list(&v["value"])?
                .iter()
                .map(|m| Row {
                    title: str_at(m, "/from/emailAddress/name").into(),
                    subtitle: str_at(m, "/subject").into(),
                    time: format!("{} UTC", str_at(m, "/receivedDateTime").get(11..16).unwrap_or("")),
                    body: str_at(m, "/body/content").into(),
                    url: None,
                })
                .collect())
        }
        GoogleCalendar | MicrosoftCalendar => {
            let (start, end) = (stamp(now), stamp(now + 31 * 86400));
            let (v, key, title, body, place) = if s.google() {
                (
                    get("www.googleapis.com", &format!("/calendar/v3/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults=4&timeMin={start}&timeMax={end}&timeZone=UTC"))?,
                    "items",
                    "/summary",
                    "/description",
                    "/location",
                )
            } else {
                (
                    get(graph, &format!("/v1.0/me/calendarView?startDateTime={start}&endDateTime={end}&$orderby=start/dateTime&$top=4&$select=subject,start,end,location,body,isCancelled"))?,
                    "value",
                    "/subject",
                    "/body/content",
                    "/location/displayName",
                )
            };
            Ok(list(&v[key])?
                .iter()
                .filter(|e| e["isCancelled"] != true && e["status"] != "cancelled")
                .map(|m| {
                    let when = |key: &str| {
                        let d = &m[key];
                        let t = str_at(d, "/dateTime");
                        t.get(..16).unwrap_or_else(|| str_at(d, "/date")).replace('T', " ")
                    };
                    let (a, b) = (when("start"), when("end"));
                    Row {
                        title: str_at(m, title).into(),
                        subtitle: format!("{}  ·  {}", a.get(..10).unwrap_or(""), str_at(m, place)),
                        time: a.get(11..).map(|t| format!("{t} UTC")).unwrap_or_default(),
                        body: format!("{a} – {b} UTC\r\n\r\n{}", str_at(m, body)),
                        url: None,
                    }
                })
                .collect())
        }
    }
}
/// Reject callbacks with ambiguous, missing or mismatched state.
pub fn callback(target: &str, state: &str) -> Option<String> {
    let query = target.strip_prefix("/?")?;
    let fields: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
    let one = |key: &str| {
        let mut v = fields.iter().filter(|(k, _)| k == key);
        let value = &v.next()?.1;
        (v.next().is_none() && !value.is_empty()).then(|| value.to_string())
    };
    (one("state")? == state && !fields.iter().any(|(k, _)| k == "error")).then(|| one("code"))?
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use Service::*;
    #[test]
    fn callbacks_are_bound_to_this_attempt() {
        assert_eq!(callback("/?state=s&code=a%2Bb", "s").unwrap(), "a+b");
        for bad in ["/?state=x&code=c", "/?state=s&state=x&code=c", "/?state=s&code=c&error=access_denied", "/?code=c", "/?state=s&code="] {
            assert!(callback(bad, "s").is_none());
        }
    }
    #[test]
    fn untrusted_links_never_become_commands() {
        assert!(github(&json!({"full_name":"a/../b"}), false).is_err());
        let r = read(GitHub, true, 0, |_, _| Ok(json!({"items":[{"number":7,"repository_url":"https://api.github.com/repos/o/r","html_url":"file:///evil"}]}))).unwrap();
        assert_eq!(r[0].url.as_deref(), Some("https://github.com/o/r/pull/7"));
    }
    #[test]
    fn reads_without_mutating() {
        let r = read(Gmail, false, 0, |_, p| {
            Ok(if p.contains("maxResults") { json!({"messages":[{"id":"a1"}]}) } else { json!({"payload":{"parts":[{"mimeType":"text/plain","body":{"data":"SG9sYQ"}}]}}) })
        })
        .unwrap();
        assert_eq!(r[0].body, "Hola");
        assert_eq!(read(Outlook, false, 0, |_, _| Ok(json!({"value":[{"body":{"content":"Hola"}}]}))).unwrap()[0].body, "Hola");
        for s in [GoogleCalendar, MicrosoftCalendar] {
            let r = read(s, false, 0, |_, p| {
                assert!(p.contains("1970-01-01T00:00:00Z"));
                let a = json!([{"start":{"dateTime":"2026-04-04T11:24:00Z"}}]);
                Ok(json!({"items":a,"value":a}))
            })
            .unwrap();
            assert_eq!(r[0].time, "11:24 UTC");
        }
        assert_eq!(read(GitHub, false, 0, |_, _| Err("Offline")), Err("Offline"));
    }
}
