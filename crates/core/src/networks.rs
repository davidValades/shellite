//! Which network this computer has joined for the first time. Windows keeps the dates; asking for them is only worth it
//! when the network is another one than before.

/// Windows writes both dates one after the other when a network is new.
const TOGETHER: u64 = 120 * 10_000_000;

/// The networks met since the start, by the number Windows gives them.
#[derive(Debug, Default)]
pub struct Networks {
    met: Vec<u128>,
    looked: bool,
}
impl Networks {
    /// `id` is the network in use now, if there is one. `dates` says when Windows first heard of it and when it was joined last,
    /// in the units of `FILETIME`. The one in use at the start was there before us and is never news.
    pub fn is_new(&mut self, id: Option<u128>, dates: impl FnOnce() -> Option<(u64, u64)>) -> bool {
        let start = !std::mem::replace(&mut self.looked, true);
        let Some(id) = id.filter(|i| !self.met.contains(i)) else { return false };
        self.met.push(id);
        !start && dates().is_some_and(|(created, joined)| joined.abs_diff(created) <= TOGETHER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SECOND: u64 = 10_000_000;
    const DAY: u64 = 86_400 * SECOND;

    #[test]
    fn only_what_windows_has_just_met_is_new() {
        let mut n = Networks::default();
        assert!(!n.is_new(Some(1), || panic!("the one at the start is not asked about")));
        assert!(n.is_new(Some(2), || Some((DAY, DAY + 3 * SECOND))));
        assert!(!n.is_new(Some(3), || Some((DAY, 9 * DAY))), "known for days");
        assert!(!n.is_new(Some(4), || None), "Windows does not say");
        for id in [None, Some(1), Some(2), Some(3)] {
            assert!(!n.is_new(id, || panic!("asked twice")));
        }
    }
    #[test]
    fn without_a_network_at_the_start_the_next_one_counts() {
        let mut n = Networks::default();
        assert!(!n.is_new(None, || panic!("nothing to ask about")));
        assert!(n.is_new(Some(7), || Some((DAY, DAY))));
    }
}
