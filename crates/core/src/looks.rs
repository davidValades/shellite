//! When to look at something that cannot say that it has changed, but leaves a mark somewhere when it does.

/// A write can precede the notification. Confirm once at the end of the
/// three-second window instead of fetching the entire list on every turn.
const AFTER: u32 = 2;
/// And after so many turns without one there is a look anyway, in case the mark is wrong.
/// Five minutes (200 * 1.5 s) keeps a safety net without waking WinRT every minute while idle.
const ANYWAY: u32 = 200;

/// Asked once every turn, with the mark as it is now.
pub struct Looks<M> {
    asked: bool,
    mark: Option<M>,
    confirm_in: u32,
    requested: bool,
    skipped: u32,
}
impl<M> Default for Looks<M> {
    fn default() -> Self {
        Looks { asked: false, mark: None, confirm_in: 0, requested: false, skipped: 0 }
    }
}
impl<M: PartialEq> Looks<M> {
    /// Is it worth a look? Without a mark it always is.
    pub fn due(&mut self, mark: Option<M>) -> bool {
        let requested = std::mem::take(&mut self.requested);
        self.asked = requested || mark.is_none() || self.mark.is_none();
        if mark.is_none() || mark != self.mark {
            self.mark = mark;
            self.confirm_in = AFTER;
        } else if self.confirm_in > 0 {
            self.confirm_in -= 1;
            if self.confirm_in > 0 && !requested {
                return false;
            }
        } else if !requested {
            if self.skipped < ANYWAY {
                self.skipped += 1;
                return false;
            }
            self.asked = true;
        }
        self.skipped = 0;
        true
    }
    /// Whether the look that is due has a reason besides the mark. Then nothing cheaper can stand in for it.
    pub fn asked(&self) -> bool {
        self.asked
    }
    /// The last look was not the whole truth, or something is about to change.
    pub fn again(&mut self) {
        self.requested = true;
    }
}

/// The mark moves with everything that is written there. A list of what matters, read from the same place, tells
/// whether any of it was about that. What is written there comes a little before the rest of Windows knows it, so
/// after a change there are more looks.
pub struct Listed<T> {
    last: Option<T>,
    more: u32,
}
impl<T> Default for Listed<T> {
    fn default() -> Self {
        Listed { last: None, more: 0 }
    }
}
impl<T: PartialEq> Listed<T> {
    /// Is it worth a look? When the list cannot be read it always is.
    pub fn due(&mut self, now: Option<T>) -> bool {
        if now.is_none() || now != self.last {
            self.last = now;
            self.more = AFTER;
            return true;
        }
        let due = self.more > 0;
        self.more = self.more.saturating_sub(1);
        due
    }
}

/// Only the notification listener can confirm that a missing mark still
/// yielded the same list. Keep checking for the mark on every 1.5 s turn.
#[derive(Default)]
pub struct NotificationPoll {
    interval: u8,
    remaining: u8,
}

impl NotificationPoll {
    pub fn due(&mut self, has_mark: bool) -> bool {
        if has_mark {
            self.reset();
        } else if self.remaining > 0 {
            self.remaining -= 1;
            return false;
        }
        true
    }

    /// After matching the previous list, wait two turns, then at most four.
    pub fn unchanged(&mut self) {
        self.interval = (self.interval.max(1) * 2).min(4);
        self.remaining = self.interval - 1;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn turns(l: &mut Looks<u32>, mark: Option<u32>, n: usize) -> usize {
        (0..n).filter(|_| l.due(mark)).count()
    }
    #[test]
    fn notification_fallback_only_slows_after_confirming_an_unchanged_list() {
        let mut poll = NotificationPoll::default();
        assert!(poll.due(false));
        assert!(poll.due(false));
        for turns in [2, 4, 4, 4] {
            poll.unchanged();
            for _ in 1..turns {
                assert!(!poll.due(false));
            }
            assert!(poll.due(false));
        }
    }

    #[test]
    fn notification_commands_changes_and_recovery_interrupt_the_wait() {
        for recovered in [false, true] {
            let mut poll = NotificationPoll::default();
            poll.unchanged();
            poll.unchanged();
            assert!(!poll.due(false));
            if recovered {
                assert!(poll.due(true));
            } else {
                poll.reset();
            }
            assert!(poll.due(false));
            poll.unchanged();
            assert!(!poll.due(false));
            assert!(poll.due(false));
        }
    }

    #[test]
    fn writes_about_something_else_need_no_look() {
        let mut l = Listed::default();
        assert!(l.due(Some([1, 2].as_slice())), "the first time");
        assert!(l.due(Some(&[1, 2])) && l.due(Some(&[1, 2])), "Windows may hear of it later than it was written");
        assert!((0..50).all(|_| !l.due(Some(&[1, 2]))));
        assert!(l.due(Some(&[1, 2, 3])), "a new one is seen in the same turn");
        assert!(l.due(Some(&[1, 2, 3])) && l.due(Some(&[1, 2, 3])) && !l.due(Some(&[1, 2, 3])));
        assert!(l.due(Some(&[2, 3])), "and one that went");
        assert!((0..5).all(|_| l.due(None)), "without a list there is no shortcut");
        assert!(l.due(Some(&[2, 3])));
    }
    #[test]
    fn looks_say_when_the_mark_is_not_the_reason() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)) && l.asked(), "the first look");
        assert!(l.due(Some(2)) && !l.asked());
        assert!(!l.due(Some(2)) && l.due(Some(2)) && !l.asked(), "the confirmation");
        l.again();
        assert!(l.due(Some(3)) && l.asked());
        turns(&mut l, Some(3), AFTER as usize);
        assert_eq!(turns(&mut l, Some(3), ANYWAY as usize), 0);
        assert!(l.due(Some(3)) && l.asked(), "the look in case the mark is wrong");
        assert!(l.due(None) && l.asked());
    }
    #[test]
    fn nothing_new_is_not_looked_at() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)), "the first time there is always something to see");
        assert_eq!(turns(&mut l, Some(1), 40), 1);
        assert!(l.due(Some(2)), "a change is seen in the same turn");
    }
    #[test]
    fn changes_get_one_late_confirmation_and_never_delay_the_next_change() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)));
        assert!(!l.due(Some(1)));
        assert!(l.due(Some(2)));
        assert!(!l.due(Some(2)));
        assert!(l.due(Some(2)), "still check three seconds after the last write");
        assert!(!l.due(Some(2)));
        assert!(l.due(Some(3)));
        assert!(l.due(Some(4)), "consecutive writes are checked right away");
        assert!(!l.due(Some(4)));
        assert!(l.due(Some(4)));
        assert!(!l.due(Some(4)));
    }
    #[test]
    fn commands_and_failures_bypass_the_wait_without_losing_the_confirmation() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)));
        l.again();
        assert!(l.due(Some(1)));
        assert!(l.due(Some(1)));
        assert!(!l.due(Some(1)));
        l.again();
        assert!(l.due(Some(2)));
        assert!(!l.due(Some(2)), "a change also satisfies a pending request");
        assert!(l.due(None));
        assert!(l.due(Some(2)), "check immediately after recovery");
    }
    #[test]
    fn a_wrong_mark_only_delays() {
        let mut l = Looks::default();
        turns(&mut l, Some(1), 1 + AFTER as usize);
        assert_eq!(turns(&mut l, Some(1), ANYWAY as usize), 0);
        assert!(l.due(Some(1)));
        assert_eq!(turns(&mut l, Some(1), ANYWAY as usize), 0, "one look, then it is quiet again");
        assert_eq!(turns(&mut l, None, 5), 5, "no mark, no shortcut");
    }
    #[test]
    fn an_unfinished_look_is_repeated() {
        let mut l = Looks::default();
        turns(&mut l, Some(1), 10);
        for _ in 0..5 {
            l.again();
            assert!(l.due(Some(1)));
        }
        assert!(!l.due(Some(1)));
    }
}
