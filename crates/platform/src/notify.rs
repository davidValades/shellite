//! Notifications that other apps show.
use crate::sqlite::{stamp as file_stamp, Db};
use crate::Post;
use smooth_core::looks::{Listed, Looks, NotificationPoll};
use smooth_core::toast::{answer, face, lines, link, Answer, Face};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
    /// What else can be done with it.
    pub answer: Answer,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    /// This sender no longer takes answers where it did.
    Moved(String),
    Clear,
    /// Nobody can see the screen, or somebody can again.
    Rest(bool),
}

/// How often to ask whether anything was written. The change event only works for packaged apps.
const TURN: Duration = Duration::from_millis(1500);
/// The same while the screen is off or locked. There is a look at once when that ends.
const RESTING: Duration = Duration::from_secs(15);

/// The list that Windows itself keeps.
fn database() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
type Stamp = (u64, SystemTime);
/// Changes whenever a notification comes or goes, and costs next to nothing to ask for. The time in the
/// folder lags behind, only an open file tells the real one.
fn stamp() -> Option<(Stamp, Option<Stamp>)> {
    let db = database()?;
    // New entries go to a second file first, which is not always there.
    Some((file_stamp(&db)?, file_stamp(&db.with_extension("db-wal"))))
}

/// Which notifications are written there and have not run out. The same file keeps the tiles, the badges and every
/// program that may send something, so most of what is written has nothing to do with them.
fn listed(db: &Db) -> Option<Vec<Vec<String>>> {
    const ALL: &CStr = c"SELECT Id, ArrivalTime FROM Notification WHERE Type LIKE 'toast%' AND (ExpiryTime = 0 OR ExpiryTime > ?1) ORDER BY Id";
    db.rows(ALL, (crate::util::now() + 11_644_473_600) * 10_000_000)
}

/// The classes that take answers, by sender. Looking for one goes through the Start menu, so even that there is none is
/// remembered, for as long as it takes to install or update a program.
#[derive(Default)]
struct Takers(HashMap<String, (Option<u128>, Instant)>);
impl Takers {
    fn of(&mut self, aumid: &str, find: impl FnOnce(&str) -> Option<u128>) -> Option<u128> {
        if let Some((class, _)) = self.0.get(aumid).filter(|(class, since)| class.is_some() || since.elapsed() < Duration::from_secs(600)) {
            return *class;
        }
        let class = find(aumid);
        self.0.insert(aumid.into(), (class, Instant::now()));
        class
    }
    fn forget(&mut self, aumid: &str) {
        self.0.remove(aumid);
    }
    /// What can really be done with a notification of this sender.
    fn check(&mut self, aumid: &str, a: Answer) -> Answer {
        if !a.needs_program() {
            return a;
        }
        match self.of(aumid, crate::activator::find) {
            Some(activator) => Answer { activator, ..a },
            None => a.without_program(),
        }
    }
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note], takers: &mut Takers) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&database()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        let answer = takers.check(&sender, answer(&xml));
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
            answer,
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
        answer: Answer::default(),
    })
}

/// Removing or clearing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now; `cleared` means the user just
/// cleared everything.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32], cleared: bool) {
    if cleared {
        gone.extend(present.iter().copied());
    }
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        // Still to be done, if the look right after it fails.
        let (mut cleared, mut forced) = (false, false);
        let mut looks = Looks::default();
        let mut toasts = Listed::default();
        let mut turn = TURN;
        let mut fallback = NotificationPoll::default();
        let mut listener_only = false;
        let mut takers = Takers::default();
        loop {
            // Every notification there is costs several calls into another process, so ask first whether
            // anything was written, and then whether it was one of them.
            let command = rx.recv_timeout(turn);
            if command.is_ok() {
                fallback.reset();
            }
            match command {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Moved(aumid)) => {
                    takers.forget(&aumid);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    (cleared, forced) = (true, true);
                    looks.again();
                }
                Ok(Cmd::Look) => looks.again(),
                Ok(Cmd::Rest(on)) => {
                    turn = if on { RESTING } else { TURN };
                    if on {
                        continue;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Before the look: what is written during it counts for the next one.
            let mark = stamp();
            if !fallback.due(mark.is_some()) || !looks.due(mark) {
                continue;
            }
            let same = !toasts.due(database().filter(|_| mark.is_some()).and_then(|p| listed(&Db::open(&p)?)));
            if same && !looks.asked() && !forced && !listener_only {
                continue;
            }
            if listener_only && mark.is_some() {
                // Refresh even with the same IDs: the database supplies faces and links.
                listener_only = false;
                forced = true;
            }
            if !allowed(l.GetAccessStatus()) {
                looks.again();
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                looks.again();
                continue;
            };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            still_gone(&mut gone, &ids, cleared);
            cleared = false;
            if !forced && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                if mark.is_none() {
                    fallback.unchanged();
                }
                continue;
            }
            fallback.reset();
            let mut now = match read(&ids, &last, &mut takers) {
                Some(v) => v,
                None if !listener_only && late < 5 => {
                    late += 1;
                    looks.again();
                    continue;
                }
                None => {
                    // Once the database is known to be absent, don't add five more
                    // retries to every new notification. Keep retrying transient failures.
                    listener_only = mark.is_none();
                    list.into_iter().filter_map(|n| ask(&n).ok()).collect()
                }
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 {
                ids
            } else {
                looks.again();
                vec![]
            };
            forced = false;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_toasts_that_have_not_run_out_are_listed() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        assert!(listed(&db).is_none(), "another build of Windows may keep them differently");
        assert!(db.rows(c"CREATE TEMP TABLE Notification (Id INTEGER, Type TEXT, ArrivalTime INTEGER, ExpiryTime INTEGER)", 0).is_some());
        assert_eq!(listed(&db).unwrap().len(), 0);
        assert!(db
            .rows(
                c"INSERT INTO Notification VALUES (1, 'toast', 5, 0), (2, 'toast', 6, 9223372036854775807), (3, 'toast', 7, 1), (4, 'tile', 8, 0), (5, 'badge', 9, 0), (6, 'toastCondensed', 10, 0)",
                0
            )
            .is_some());
        assert_eq!(listed(&db).unwrap(), [["1", "5"], ["2", "6"], ["6", "10"]]);
    }

    #[test]
    fn a_sender_is_looked_up_once() {
        let mut t = Takers::default();
        assert_eq!(t.of("a", |_| Some(5)), Some(5));
        assert_eq!(t.of("a", |_| panic!("known already")), Some(5));
        assert_eq!(t.of("b", |_| None), None);
        assert_eq!(t.of("b", |_| panic!("known not to be there")), None);
        // Nobody was there any more, so the next notification asks again.
        t.forget("a");
        assert_eq!(t.of("a", |_| Some(6)), Some(6));
        assert_eq!(t.of("b", |_| panic!("nothing was said about this one")), None);
    }

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        still_gone(&mut gone, &[1, 2, 3], true);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1], false);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3], false);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4], false);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[], false);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8], false);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8], false);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }
}
