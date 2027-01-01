//! What the settings offer and say about turning off Windows Search and Widgets.
use smooth_core::i18n::tr;
use smooth_platform::search_policy::{cancelled, refused, Choice, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Nothing,
    /// A switch that is off.
    Off,
    /// A switch that is on.
    On,
    Restore,
    /// One is off and the other could be.
    Both,
}
pub fn offer(c: Choice, desktop: bool) -> Offer {
    match (c.ours(), c.can_disable() && desktop) {
        (true, true) => Offer::Both,
        (true, false) if c.each() == [Value::Ours; 2] => Offer::On,
        (true, false) => Offer::Restore,
        (false, true) => Offer::Off,
        (false, false) => Offer::Nothing,
    }
}
fn names() -> [&'static str; 2] {
    ["Windows Search", tr("Widgets")]
}
fn managed(name: &str) -> String {
    tr("{} is managed by another program or organisation").replace("{}", name)
}
/// The line below.
pub fn about(c: Choice) -> String {
    if c.doubtful() {
        return tr("Something else may have changed this after Shellite").into();
    }
    match c.each().iter().position(|v| *v == Value::Managed) {
        Some(n) => managed(names()[n]),
        None => tr("All users · Administrator required · Next sign-in").into(),
    }
}
/// What to say after a request. Each of the two may have gone its own way.
pub fn outcome(off: bool, before: Choice, after: Choice, r: std::io::Result<()>) -> Option<(String, String)> {
    if r.as_ref().is_err_and(cancelled) {
        return Some((tr("Windows Search and Widgets stay as they are").into(), String::new()));
    }
    let failed = || tr("That did not work").to_string();
    let why = |e: &std::io::Error| format!("Shellite · {e}");
    if !off {
        return r.err().map(|e| (failed(), why(&e)));
    }
    let done = |v: Value| matches!(v, Value::Ours | Value::Doubtful);
    let (mut title, mut left) = (None, vec![]);
    for ((name, was), now) in names().into_iter().zip(before.each()).zip(after.each()) {
        match &r {
            _ if done(now) => title = Some(tr("Only {} could be turned off").replace("{}", name)),
            _ if was == Value::Managed || now == Value::Managed => left.push(managed(name)),
            Err(e) if refused(e) => left.push(tr("Windows does not let any program turn off {}").replace("{}", name)),
            Err(e) => left.push(why(e)),
            Ok(()) => left.push(name.into()),
        }
    }
    left.dedup();
    if left.is_empty() {
        return r.err().map(|e| (failed(), why(&e)));
    }
    Some((title.unwrap_or_else(failed), left.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Error;
    use Value::*;

    fn c(search: Value, widgets: Value) -> Choice {
        Choice { search, widgets }
    }
    #[test]
    fn one_of_the_two_is_still_offered() {
        let all = [(c(Absent, Absent), Offer::Off), (c(Ours, Ours), Offer::On), (c(Ours, Absent), Offer::Both), (c(Absent, Managed), Offer::Off), (c(Managed, Managed), Offer::Nothing)];
        for (c, o) in all.into_iter().chain([(c(Ours, Managed), Offer::Restore), (c(Doubtful, Ours), Offer::Restore), (c(Absent, Doubtful), Offer::Both)]) {
            assert_eq!(offer(c, true), o, "{c:?}");
        }
        // Next to Explorer nothing is turned off, but it can always be taken back.
        assert_eq!([c(Absent, Absent), c(Ours, Absent), c(Managed, Doubtful)].map(|c| offer(c, false)), [Offer::Nothing, Offer::Restore, Offer::Restore]);
        assert!(about(c(Absent, Managed)).contains(tr("Widgets")) && about(c(Managed, Absent)).contains("Windows Search"));
        assert_ne!(about(c(Ours, Doubtful)), about(c(Ours, Ours)));
    }
    #[test]
    fn it_says_which_one_did_not_go_off_and_why() {
        let err = |code| Err(Error::from_raw_os_error(code));
        let say = |before, after, r| outcome(true, before, after, r);
        assert_eq!(say(c(Absent, Absent), c(Ours, Ours), Ok(())), None);
        let (title, body) = say(c(Absent, Absent), c(Ours, Absent), err(5)).unwrap();
        assert!(title.contains("Windows Search") && body.contains(tr("Widgets")) && !body.contains("Shellite"), "{title}: {body}");
        let (title, body) = say(c(Managed, Absent), c(Managed, Ours), Ok(())).unwrap();
        assert!(title.contains(tr("Widgets")) && body.contains("Windows Search"));
        // Neither of them, and no permission at all.
        let (title, body) = say(c(Absent, Absent), c(Absent, Absent), err(5)).unwrap();
        assert!(title == tr("That did not work") && body.lines().count() == 2);
        for code in [1223, 0x800704C7u32 as i32] {
            let (title, body) = say(c(Absent, Absent), c(Absent, Absent), err(code)).unwrap();
            assert!(title != tr("That did not work") && body.is_empty());
        }
        assert_eq!(outcome(false, c(Ours, Ours), c(Absent, Absent), Ok(())), None);
        assert!(outcome(false, c(Ours, Ours), c(Absent, Ours), err(5)).is_some());
    }
}
