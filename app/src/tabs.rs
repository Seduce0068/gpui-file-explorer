// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tab state for the explorer: each tab owns a directory and its navigation
//! history. Pure state (no GPUI) so switching/closing rules can be tested.

use std::path::PathBuf;

use crate::history::History;
use crate::settings::MAX_TABS;

/// One tab: a directory plus its back/forward history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub cwd: PathBuf,
    pub history: History,
}

impl Tab {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            history: History::new(),
        }
    }
}

/// Ordered tabs with one active tab. Invariant: `tabs` is never empty.
const MAX_CLOSED_TABS: usize = 20;

#[derive(Debug, Clone)]

pub struct Tabs {
    tabs: Vec<Tab>,
    active: usize,
    /// Recently closed tabs, most recent last. The whole tab (cwd *and*
    /// back/forward history) is kept so Ctrl+Shift+T matches the session
    /// restore path, which also reattaches per-tab history (BE07).
    /// In-memory only.
    closed: Vec<Tab>,
}

impl Tabs {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            tabs: vec![Tab::new(cwd)],
            active: 0,
            closed: Vec::new(),
        }
    }

    /// Restore tabs from persisted directories. Returns `None` when the list
    /// is empty (callers fall back to a single default tab). The active index
    /// is clamped into range.
    pub fn from_paths(paths: Vec<PathBuf>, active: usize) -> Option<Self> {
        if paths.is_empty() {
            return None;
        }
        let tabs: Vec<Tab> = paths.into_iter().map(Tab::new).collect();
        let active = active.min(tabs.len() - 1);
        Some(Self {
            tabs,
            active,
            closed: Vec::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn has_closed_tabs(&self) -> bool {
        !self.closed.is_empty()
    }

    fn push_closed_into(closed: &mut Vec<Tab>, tab: Tab) {
        closed.push(tab);
        if closed.len() > MAX_CLOSED_TABS {
            closed.remove(0);
        }
    }

    /// Store the current directory/history into the active tab (called after
    /// navigation before switching/closing tabs).
    pub fn sync(&mut self, cwd: PathBuf, history: History) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.cwd = cwd;
            tab.history = history;
        }
    }

    /// True while another tab may be opened. The runtime cap is a state
    /// invariant, not just a UI hint: every path that creates a tab must check
    /// this (the app routes all four through its `try_new_tab` guard, BE01).
    pub fn can_open_tab(&self) -> bool {
        self.tabs.len() < MAX_TABS
    }

    /// Append a new tab and make it active. Returns its index. Callers must
    /// have checked [`Self::can_open_tab`] first; unguarded callers could push
    /// past `MAX_TABS`.
    pub fn new_tab(&mut self, cwd: PathBuf) -> usize {
        self.tabs.push(Tab::new(cwd));
        self.active = self.tabs.len() - 1;
        self.active
    }

    /// Duplicate the tab at `index`, inserting the copy right after it and
    /// activating it. Returns `None` when the tab cap is reached or `index` is
    /// out of range.
    pub fn duplicate_at(&mut self, index: usize) -> Option<Tab> {
        if !self.can_open_tab() || index >= self.tabs.len() {
            return None;
        }
        let cwd = self.tabs[index].cwd.clone();
        let insert_at = index + 1;
        self.tabs.insert(insert_at, Tab::new(cwd));
        self.active = insert_at;
        Some(self.tabs[self.active].clone())
    }

    /// Make `index` active and return a copy of the tab, or `None` when the
    /// index is out of range or already active.
    pub fn activate(&mut self, index: usize) -> Option<Tab> {
        if index >= self.tabs.len() || index == self.active {
            return None;
        }
        self.active = index;
        Some(self.tabs[index].clone())
    }

    /// Close the tab at `index`. Returns `(active_tab, active_changed)`, or
    /// `None` when this is the last tab or `index` is out of range.
    pub fn close_at(&mut self, index: usize) -> Option<(Tab, bool)> {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return None;
        }
        let closed = self.tabs.remove(index);
        Self::push_closed_into(&mut self.closed, closed);
        let active_changed = index == self.active;
        if index < self.active {
            self.active -= 1;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        Some((self.tabs[self.active].clone(), active_changed))
    }

    /// Close the active tab. Returns the new active tab, or `None` when this is
    /// the last tab (closing it is refused).
    #[cfg(test)]
    pub fn close_active(&mut self) -> Option<Tab> {
        self.close_at(self.active).map(|(tab, _)| tab)
    }

    /// Close every tab except `keep_index`. Returns `(kept_tab, active_changed)`,
    /// or `None` when there is only one tab or `keep_index` is out of range.
    pub fn close_others(&mut self, keep_index: usize) -> Option<(Tab, bool)> {
        if self.tabs.len() <= 1 || keep_index >= self.tabs.len() {
            return None;
        }
        let active_changed = self.active != keep_index;
        let mut kept = None;
        for (i, tab) in self.tabs.drain(..).enumerate() {
            if i == keep_index {
                kept = Some(tab);
            } else {
                Self::push_closed_into(&mut self.closed, tab);
            }
        }
        let kept = kept?;
        self.tabs.push(kept);
        self.active = 0;
        Some((self.tabs[0].clone(), active_changed))
    }

    /// Close all tabs strictly to the right of `index`. Returns
    /// `(active_tab, active_changed)`, or `None` when `index` is already the
    /// last tab or out of range.
    pub fn close_to_right(&mut self, index: usize) -> Option<(Tab, bool)> {
        if index + 1 >= self.tabs.len() {
            return None;
        }
        let active_changed = self.active > index;
        for tab in self.tabs.drain(index + 1..) {
            Self::push_closed_into(&mut self.closed, tab);
        }
        if active_changed {
            self.active = index;
        }
        Some((self.tabs[self.active].clone(), active_changed))
    }

    /// Close all tabs strictly to the left of `index`. Returns
    /// `(active_tab, active_changed)`, or `None` when `index == 0` or out of
    /// range.
    pub fn close_to_left(&mut self, index: usize) -> Option<(Tab, bool)> {
        if index == 0 || index >= self.tabs.len() {
            return None;
        }
        let active_changed = self.active < index;
        for tab in self.tabs.drain(0..index) {
            Self::push_closed_into(&mut self.closed, tab);
        }
        if active_changed {
            self.active = 0;
        } else {
            self.active -= index;
        }
        Some((self.tabs[self.active].clone(), active_changed))
    }

    /// Reopen the most recently closed tab with its cwd *and* history intact.
    /// Returns the restored tab, or `None` when there is nothing to restore or
    /// the cap is reached. The cap is checked before popping so a refused
    /// restore never discards the closed tab (BE01/BE07).
    pub fn restore_last_closed(&mut self) -> Option<Tab> {
        if !self.can_open_tab() {
            return None;
        }
        let tab = self.closed.pop()?;
        self.tabs.push(tab.clone());
        self.active = self.tabs.len() - 1;
        Some(tab)
    }

    /// Move the active tab one position to the left. Returns `false` when it
    /// is already the first tab.
    pub fn move_active_left(&mut self) -> bool {
        if self.active == 0 {
            return false;
        }
        self.tabs.swap(self.active, self.active - 1);
        self.active -= 1;
        true
    }

    /// Move the active tab one position to the right. Returns `false` when it
    /// is already the last tab.
    pub fn move_active_right(&mut self) -> bool {
        if self.active + 1 >= self.tabs.len() {
            return false;
        }
        self.tabs.swap(self.active, self.active + 1);
        self.active += 1;
        true
    }

    /// Activate the next tab (wrapping around).
    pub fn next(&mut self) -> Tab {
        self.active = (self.active + 1) % self.tabs.len();
        self.tabs[self.active].clone()
    }

    /// Activate the previous tab (wrapping around).
    pub fn prev(&mut self) -> Tab {
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        self.tabs[self.active].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::Tabs;
    use crate::history::History;
    use std::path::PathBuf;

    fn p(value: &str) -> PathBuf {
        PathBuf::from(value)
    }

    #[test]
    fn starts_with_one_active_tab() {
        let tabs = Tabs::new(p("/a"));
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(tabs.active().cwd, p("/a"));
        assert!(!tabs.has_closed_tabs());
    }

    #[test]
    fn sync_updates_only_the_active_tab() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        let mut history = History::new();
        history.visit(p("/b"), p("/c"));
        let expected = history.snapshot();
        assert_eq!(
            expected.back,
            vec![p("/b")],
            "fixture must record a back entry"
        );
        assert!(expected.forward.is_empty());
        tabs.sync(p("/c"), history);
        assert_eq!(tabs.tabs()[1].cwd, p("/c"));
        assert_eq!(tabs.tabs()[0].cwd, p("/a"));
        assert_eq!(
            tabs.tabs()[1].history.snapshot(),
            expected,
            "synced history must be saved into the active tab"
        );
        assert_eq!(
            tabs.tabs()[1].history.peek_back(&p("/c")),
            Some(p("/b")),
            "the back navigation must be usable after the sync"
        );
        assert_eq!(
            tabs.tabs()[0].history.snapshot(),
            History::new().snapshot(),
            "inactive tab's history must be untouched"
        );
    }

    #[test]
    fn activate_switches_and_rejects_invalid_or_same() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        assert!(tabs.activate(1).is_none(), "already active");
        let tab = tabs.activate(0).expect("valid index");
        assert_eq!(tab.cwd, p("/a"));
        assert_eq!(tabs.active_index(), 0);
        assert!(tabs.activate(5).is_none());
    }

    #[test]
    fn closing_the_last_tab_is_refused() {
        let mut tabs = Tabs::new(p("/a"));
        assert!(tabs.close_active().is_none());
        assert!(tabs.close_at(0).is_none());
        assert_eq!(tabs.len(), 1);
    }

    #[test]
    fn close_active_selects_a_neighbour() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        let next = tabs.close_active().expect("closed");
        assert_eq!(next.cwd, p("/b"));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert!(tabs.has_closed_tabs());
    }

    #[test]
    fn close_active_keeps_index_when_closing_a_non_last_tab() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        assert!(tabs.activate(0).is_some(), "make /a active");
        let next = tabs.close_active().expect("closed");
        assert_eq!(next.cwd, p("/b"));
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(tabs.len(), 2);
        let order: Vec<_> = tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        assert_eq!(order, vec![p("/b"), p("/c")]);
    }

    #[test]
    fn close_at_handles_inactive_before_and_after_active() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        tabs.activate(1); // active = /b (index 1)

        // Closing before active shifts active index left without changing active tab.
        let (active, changed) = tabs.close_at(0).expect("close /a");
        assert_eq!(active.cwd, p("/b"));
        assert!(!changed);
        assert_eq!(tabs.active_index(), 0);

        // Closing after active keeps active index and tab unchanged.
        let (active, changed) = tabs.close_at(1).expect("close /c");
        assert_eq!(active.cwd, p("/b"));
        assert!(!changed);
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(tabs.len(), 1);

        // Out-of-range and last-tab refusals.
        assert!(tabs.close_at(0).is_none());
        assert!(tabs.close_at(5).is_none());
    }

    #[test]
    fn close_others_keeps_only_target_and_records_closed_tabs() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        // active = /c (index 2); keep /b (index 1)
        let (kept, changed) = tabs.close_others(1).expect("close others");
        assert_eq!(kept.cwd, p("/b"));
        assert!(changed);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.active_index(), 0);
        assert!(tabs.close_others(0).is_none());
        // Most recently pushed closed tab is /c, then /a.
        assert_eq!(tabs.restore_last_closed().map(|t| t.cwd), Some(p("/c")));
        assert_eq!(tabs.restore_last_closed().map(|t| t.cwd), Some(p("/a")));
    }

    #[test]
    fn close_to_right_and_left_update_active_and_closed_stack() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        tabs.new_tab(p("/d"));
        // active = /d (3). Close right of /b (1) -> removes /c, /d; active becomes /b (1).
        let (active, changed) = tabs.close_to_right(1).expect("close right");
        assert_eq!(active.cwd, p("/b"));
        assert!(changed);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert!(tabs.close_to_right(1).is_none());

        // Add /e, active = /e (2). Close left of /b (1) -> removes /a; active shifts to 1 (/e).
        tabs.new_tab(p("/e"));
        let (active, changed) = tabs.close_to_left(1).expect("close left");
        assert_eq!(active.cwd, p("/e"));
        assert!(!changed);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(tabs.len(), 2);
        assert!(tabs.close_to_left(0).is_none());
    }

    #[test]
    fn duplicate_at_inserts_adjacent_and_respects_cap() {
        use super::MAX_TABS;

        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        let dup = tabs.duplicate_at(0).expect("duplicate /a");
        assert_eq!(dup.cwd, p("/a"));
        assert_eq!(tabs.active_index(), 1);
        let order: Vec<_> = tabs.tabs().iter().map(|t| t.cwd.clone()).collect();
        assert_eq!(order, vec![p("/a"), p("/a"), p("/b")]);

        assert!(tabs.duplicate_at(99).is_none());

        while tabs.len() < MAX_TABS {
            tabs.new_tab(p("/fill"));
        }
        assert!(tabs.duplicate_at(0).is_none());
    }

    #[test]
    fn restore_last_closed_reopens_most_recent_tab() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        tabs.close_active();
        tabs.close_active();
        assert_eq!(tabs.len(), 1);

        assert_eq!(tabs.restore_last_closed().map(|tab| tab.cwd), Some(p("/b")));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active().cwd, p("/b"));

        assert_eq!(tabs.restore_last_closed().map(|tab| tab.cwd), Some(p("/c")));
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs.restore_last_closed(), None);
        assert!(!tabs.has_closed_tabs());
    }

    #[test]
    fn restore_last_closed_reattaches_back_history() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        let mut history = History::new();
        history.visit(p("/b"), p("/child"));
        tabs.sync(p("/child"), history);

        assert!(tabs.close_active().is_some(), "close /child (/b) tab");
        let restored = tabs
            .restore_last_closed()
            .expect("closed tab must be restored");
        assert_eq!(restored.cwd, p("/child"));
        assert_eq!(
            restored.history.peek_back(&restored.cwd),
            Some(p("/b")),
            "the restored tab must keep the history that go_back() peeks"
        );
        let expected = restored.history.snapshot();
        assert_eq!(tabs.active().history.snapshot(), expected);
    }

    #[test]
    fn can_open_tab_enforces_the_cap_at_the_31_32_boundary() {
        use super::MAX_TABS;

        assert_eq!(MAX_TABS, 32, "boundary fixtures assume the current cap");
        let mut tabs = Tabs::new(p("/0"));
        for index in 1..MAX_TABS - 1 {
            assert!(
                tabs.can_open_tab(),
                "tab {index} must still be below the cap"
            );
            tabs.new_tab(p(&format!("/{index}")));
        }
        assert_eq!(tabs.len(), MAX_TABS - 1);
        assert!(tabs.can_open_tab(), "31 tabs: one slot remains");

        tabs.new_tab(p("/31"));
        assert_eq!(tabs.len(), MAX_TABS);
        assert!(!tabs.can_open_tab(), "32 tabs: the cap is reached");

        tabs.close_active().expect("close a tab");
        assert_eq!(tabs.len(), MAX_TABS - 1);
        tabs.new_tab(p("/31-again"));
        assert_eq!(tabs.len(), MAX_TABS);
        assert_eq!(
            tabs.restore_last_closed(),
            None,
            "restore must refuse at the cap, not bypass it"
        );
        tabs.close_active().expect("make room again");
        assert_eq!(
            tabs.restore_last_closed().map(|tab| tab.cwd),
            Some(p("/31-again")),
            "the earlier refusal must not have consumed the closed tab"
        );
        assert!(!tabs.can_open_tab(), "restoring back to the cap is allowed");
        assert_eq!(tabs.restore_last_closed(), None, "closed list is empty");
    }

    #[test]
    fn from_paths_restores_and_clamps_active() {
        let tabs = Tabs::from_paths(vec![p("/a"), p("/b"), p("/c")], 1).expect("tabs");
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(tabs.active().cwd, p("/b"));

        let tabs = Tabs::from_paths(vec![p("/a")], 99).expect("tabs");
        assert_eq!(tabs.active_index(), 0);

        assert!(Tabs::from_paths(Vec::new(), 0).is_none());
    }

    #[test]
    fn moving_tabs_reorders_and_keeps_active() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        assert!(tabs.move_active_left());
        let order: Vec<_> = tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        assert_eq!(order, vec![p("/a"), p("/c"), p("/b")]);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(tabs.active().cwd, p("/c"));

        assert!(tabs.move_active_right());
        let order: Vec<_> = tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        assert_eq!(order, vec![p("/a"), p("/b"), p("/c")]);
        assert_eq!(tabs.active_index(), 2);
        assert!(!tabs.move_active_right());
    }

    #[test]
    fn moving_a_single_tab_is_a_noop() {
        let mut tabs = Tabs::new(p("/a"));
        assert!(!tabs.move_active_left());
        assert!(!tabs.move_active_right());
        assert_eq!(tabs.active_index(), 0);
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut tabs = Tabs::new(p("/a"));
        tabs.new_tab(p("/b"));
        tabs.new_tab(p("/c"));
        assert_eq!(tabs.next().cwd, p("/a"));
        assert_eq!(tabs.next().cwd, p("/b"));
        assert_eq!(tabs.prev().cwd, p("/a"));
        assert_eq!(tabs.prev().cwd, p("/c"));
    }
}
