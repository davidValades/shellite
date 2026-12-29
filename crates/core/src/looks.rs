//! When to look at something that cannot say that it has changed, but leaves a mark somewhere when it does.

/// So many looks follow a change: the mark may be there a moment before the thing itself.
const AFTER: u32 = 2;
/// And after so many turns without one there is a look anyway, in case the mark is wrong.
const ANYWAY: u32 = 40;

/// Asked once every turn, with the mark as it is now.
pub struct Looks<M> {
    mark: Option<M>,
    more: u32,
    skipped: u32,
}
impl<M> Default for Looks<M> {
    fn default() -> Self {
        Looks { mark: None, more: 0, skipped: 0 }
    }
}
impl<M: PartialEq> Looks<M> {
    /// Is it worth a look? Without a mark it always is.
    pub fn due(&mut self, mark: Option<M>) -> bool {
        if mark.is_none() || mark != self.mark {
            self.mark = mark;
            self.more = AFTER;
        } else if self.more > 0 {
            self.more -= 1;
        } else if self.skipped < ANYWAY {
            self.skipped += 1;
            return false;
        }
        self.skipped = 0;
        true
    }
    /// The last look was not the whole truth, or something is about to change.
    pub fn again(&mut self) {
        self.more = self.more.max(1);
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
    fn nothing_new_is_not_looked_at() {
        let mut l = Looks::default();
        assert!(l.due(Some(1)), "the first time there is always something to see");
        assert_eq!(turns(&mut l, Some(1), 40), AFTER as usize);
        assert!(l.due(Some(2)), "a change is seen in the same turn");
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
