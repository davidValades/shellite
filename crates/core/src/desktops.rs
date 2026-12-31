//! Ordered desktops. Window ids are opaque and only live as long as their windows.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Create,
    Left,
    Right,
    Close,
    Select(usize),
    CloseAt(usize),
    Move(isize, usize),
    MoveNew(isize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desktops {
    groups: Vec<Vec<isize>>,
    current: usize,
}

impl Default for Desktops {
    fn default() -> Self {
        Self { groups: vec![vec![]], current: 0 }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub hide: Vec<isize>,
    pub show: Vec<isize>,
}

impl Desktops {
    pub fn current(&self) -> usize {
        self.current
    }

    pub fn groups(&self) -> &[Vec<isize>] {
        &self.groups
    }

    /// Both lists come from the same refresh. A window that shows itself joins the
    /// current desktop. A window in neither list has closed or withdrawn itself.
    pub fn refresh(&mut self, visible: &[isize], hidden: &[isize]) {
        for group in &mut self.groups {
            group.retain(|w| hidden.contains(w) && !visible.contains(w));
        }
        self.groups[self.current].extend_from_slice(visible);
    }

    /// Compare membership with reality, including any previous show that failed.
    pub fn apply(&mut self, command: Command, visible: &[isize], hidden: &[isize]) -> Changes {
        self.apply_with_dialogs(command, visible, hidden, &[])
    }

    pub fn apply_with_dialogs(&mut self, command: Command, visible: &[isize], hidden: &[isize], dialogs: &[isize]) -> Changes {
        self.refresh(visible, hidden);
        let command = if command == Command::Close { Command::CloseAt(self.current) } else { command };
        match command {
            Command::Create => {
                self.current = self.groups.len();
                self.groups.push(vec![]);
            }
            Command::Left => self.current = self.current.saturating_sub(1),
            Command::Right => self.current = (self.current + 1).min(self.groups.len() - 1),
            Command::Select(i) if i < self.groups.len() => self.current = i,
            Command::CloseAt(i) if i < self.groups.len() && self.groups.len() > 1 => {
                let old = self.groups.remove(i);
                if self.current >= i {
                    self.current = self.current.saturating_sub(1);
                }
                self.groups[i.saturating_sub(1)].extend(old);
            }
            Command::Move(w, _) | Command::MoveNew(w) => {
                if let Some(from) = self.groups.iter().position(|g| g.contains(&w)) {
                    let to = if let Command::Move(_, to) = command {
                        to
                    } else {
                        self.groups.push(vec![]);
                        self.groups.len() - 1
                    };
                    if let Ok([source, target]) = self.groups.get_disjoint_mut([from, to]) {
                        target.extend(source.extract_if(.., |id| *id == w || dialogs.contains(id)));
                    }
                }
            }
            _ => {}
        }
        let here = &self.groups[self.current];
        Changes { hide: visible.iter().copied().filter(|w| !here.contains(w)).collect(), show: hidden.iter().copied().filter(|w| here.contains(w)).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command::*, *};

    #[test]
    fn switches_stop_at_the_ends_and_creation_goes_to_the_end() {
        let mut d = Desktops::default();
        for command in [Left, Right, Close] {
            assert_eq!(d.apply(command, &[1, 2], &[]), Changes::default());
        }
        assert_eq!(d.apply(Create, &[1, 2], &[]).hide, [1, 2]);
        assert_eq!(d.apply(Right, &[], &[1, 2]), Changes::default());
        assert_eq!(d.apply(Left, &[3], &[1, 2]), Changes { hide: vec![3], show: vec![1, 2] });
        d.apply(Create, &[1, 2], &[3]);
        assert_eq!(d.current(), 2);
        assert_eq!(d.groups(), [vec![1, 2], vec![3], vec![]]);
    }

    #[test]
    fn closing_keeps_the_windows_and_prefers_the_left_neighbour() {
        let mut d = Desktops::default();
        d.apply(Create, &[1], &[]);
        d.apply(Create, &[2], &[1]);
        d.apply(Left, &[3], &[1, 2]);
        assert_eq!(d.apply(Close, &[2], &[1, 3]), Changes { hide: vec![], show: vec![1] });
        assert_eq!(d.current(), 0);
        assert_eq!(d.groups(), [vec![1, 2], vec![3]]);
        assert_eq!(d.apply(Close, &[1, 2], &[3]).show, [3]);
        assert_eq!(d.groups(), [vec![3, 1, 2]]);
    }

    #[test]
    fn moving_does_not_switch_or_invent_windows() {
        let mut d = Desktops::default();
        d.apply(Create, &[1], &[]);
        assert_eq!(d.apply(Move(2, 0), &[2], &[1]).hide, [2]);
        assert_eq!(d.apply(Move(1, 1), &[], &[1, 2]).show, [1]);
        for command in [Move(1, 1), Move(1, 5), Move(9, 0)] {
            assert_eq!(d.apply(command, &[1], &[2]), Changes::default());
        }
        assert_eq!(d.current(), 1);
        assert_eq!(d.groups(), [vec![2], vec![1]]);
    }

    #[test]
    fn move_to_new_keeps_dialogs_and_closing_another_desktop_keeps_selection() {
        let mut d = Desktops::default();
        assert_eq!(d.apply_with_dialogs(MoveNew(1), &[1, 2, 3], &[], &[3, 5]).hide, [1, 3]);
        assert_eq!(d.current(), 0);
        d.apply(Create, &[2], &[1, 3]);
        assert_eq!(d.apply(CloseAt(1), &[4], &[1, 2, 3]), Changes::default());
        assert_eq!(d.groups(), [vec![2, 1, 3], vec![4]]);
        assert_eq!(d.current(), 1);
        assert_eq!(d.apply(Select(0), &[4], &[1, 2, 3]).show, [1, 2, 3]);
        assert_eq!(d.apply(CloseAt(1), &[1, 2, 3], &[4]).show, [4]);
        for cmd in [MoveNew(9), Select(1), CloseAt(1), CloseAt(0)] {
            assert_eq!(d.apply(cmd, &[1, 2, 3, 4], &[]), Changes::default());
            assert_eq!(d.groups().len(), 1);
        }
    }

    #[test]
    fn closed_windows_vanish_and_reappearing_windows_follow_the_user() {
        let mut d = Desktops::default();
        d.apply(Create, &[1, 2, 3], &[]);
        d.refresh(&[4], &[1, 2, 3]);
        d.refresh(&[2, 5], &[1]);
        assert_eq!(d.groups(), [vec![1], vec![2, 5]]);
        assert_eq!(d.apply(Left, &[2, 5], &[1]).show, [1]);
        // The first attempt to bring 1 back failed.
        assert_eq!(d.apply(Left, &[], &[1, 2, 5]).show, [1]);
    }
}
