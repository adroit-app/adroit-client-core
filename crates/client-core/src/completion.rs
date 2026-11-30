//! Completions acknowledged in this window, separate from reported state.

use std::collections::HashSet;

use adroit_model::{TerminalSession, Tree};

use crate::attention::State;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completions {
    seen: HashSet<String>,
    seen_terminals: HashSet<u128>,
}

/// What the focused window shows while the user is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewed<'a> {
    Session(&'a str),
    Terminal(u128),
}

impl Completions {
    /// The completions seen, of `sessions`, each by its id and how it
    /// stands, and of the terminals `tree` lists, `shown` being what the user
    /// looks at now.
    pub fn updated(
        &self,
        sessions: impl IntoIterator<Item = (String, State)>,
        tree: &Tree,
        shown: Option<Viewed>,
    ) -> Self {
        let seen = sessions
            .into_iter()
            .filter(|(_, state)| *state == State::Done)
            .filter(|(id, _)| self.seen.contains(id) || shown == Some(Viewed::Session(id)))
            .map(|(id, _)| id)
            .collect();

        let seen_terminals = tree
            .worktrees()
            .flat_map(|w| w.terminals.iter())
            .filter(|t| t.state == Some(adroit_model::State::Done))
            .filter(|t| {
                self.seen_terminals.contains(&t.id) || shown == Some(Viewed::Terminal(t.id))
            })
            .map(|t| t.id)
            .collect();
        Self {
            seen,
            seen_terminals,
        }
    }

    /// How the session `id`, standing as `state`, stands as this window
    /// marks it: a completion seen stands idle.
    pub fn state<'a>(&self, id: &str, state: &'a State) -> &'a State {
        if *state == State::Done && self.seen.contains(id) {
            &State::Idle
        } else {
            state
        }
    }

    /// How the program in `terminal` stands, as this window marks it; `None`
    /// while it has reported nothing.
    pub fn terminal_state(&self, terminal: &TerminalSession) -> Option<State> {
        let state = State::from(terminal.state.as_ref()?);
        if state == State::Done && self.seen_terminals.contains(&terminal.id) {
            Some(State::Idle)
        } else {
            Some(state)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::Wait;
    use adroit_model::testing;

    const ID: &str = "review";

    fn listed(state: &State) -> Vec<(String, State)> {
        vec![(ID.to_string(), state.clone())]
    }

    fn none() -> adroit_model::Tree {
        adroit_model::Tree::default()
    }

    #[test]
    fn an_unviewed_completion_keeps_its_check() {
        let marks = Completions::default().updated(listed(&State::Done), &none(), None);
        assert_eq!(marks.state(ID, &State::Done), &State::Done);
    }

    #[test]
    fn viewing_a_completion_clears_its_check_across_refreshes_and_tab_switches() {
        let done = State::Done;
        let marks =
            Completions::default().updated(listed(&done), &none(), Some(Viewed::Session(ID)));
        assert_eq!(marks.state(ID, &done), &State::Idle);
        let marks = marks.updated(
            listed(&done),
            &none(),
            Some(Viewed::Session("another-session")),
        );
        assert_eq!(marks.state(ID, &done), &State::Idle);
    }

    #[test]
    fn a_new_turn_completed_out_of_view_gets_a_new_check() {
        let marks = Completions::default().updated(
            listed(&State::Done),
            &none(),
            Some(Viewed::Session(ID)),
        );
        let marks = marks.updated(listed(&State::Working), &none(), None);
        assert_eq!(marks.state(ID, &State::Working), &State::Working);
        let marks = marks.updated(listed(&State::Done), &none(), None);
        assert_eq!(marks.state(ID, &State::Done), &State::Done);
    }

    #[test]
    fn a_completion_already_on_screen_is_seen() {
        let marks = Completions::default().updated(
            listed(&State::Working),
            &none(),
            Some(Viewed::Session(ID)),
        );
        let marks = marks.updated(listed(&State::Done), &none(), Some(Viewed::Session(ID)));
        assert_eq!(marks.state(ID, &State::Done), &State::Idle);
    }

    #[test]
    fn viewing_does_not_clear_work_waiting_or_failure() {
        for state in [
            State::Idle,
            State::Working,
            State::Waiting(Wait::Permission),
            State::Failed,
        ] {
            let marks =
                Completions::default().updated(listed(&state), &none(), Some(Viewed::Session(ID)));
            assert_eq!(marks.state(ID, &state), &state);
        }
    }

    fn terminal(
        state: Option<adroit_model::State>,
    ) -> (adroit_model::TerminalSession, adroit_model::Tree) {
        let t = adroit_model::TerminalSession {
            state,
            ..testing::shell(7, "/project")
        };
        let tree = testing::tree().terminal(t.clone()).build();
        assert!(tree.terminal(7).is_some());
        (t, tree)
    }

    #[test]
    fn a_terminal_s_finished_program_keeps_its_check_until_the_terminal_is_viewed() {
        let (t, tree) = terminal(Some(adroit_model::State::Done));
        let marks = Completions::default().updated(Vec::new(), &tree, None);
        assert_eq!(marks.terminal_state(&t), Some(State::Done));
        let marks = marks.updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
        assert_eq!(marks.terminal_state(&t), Some(State::Idle));
        let marks = marks.updated(Vec::new(), &tree, None);
        assert_eq!(marks.terminal_state(&t), Some(State::Idle));
    }

    #[test]
    fn a_terminal_whose_program_reports_nothing_has_no_state() {
        let (t, tree) = terminal(None);
        let marks = Completions::default().updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
        assert_eq!(marks.terminal_state(&t), None);
    }

    #[test]
    fn viewing_a_terminal_does_not_clear_its_work_or_failure() {
        use adroit_model::{State as Reported, Wait as Waits};
        for (reported, marked) in [
            (Reported::Working, State::Working),
            (Reported::Waiting(Waits::Input), State::Waiting(Wait::Input)),
            (Reported::Failed, State::Failed),
        ] {
            let (t, tree) = terminal(Some(reported));
            let marks =
                Completions::default().updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
            assert_eq!(marks.terminal_state(&t), Some(marked));
        }
    }

    #[test]
    fn a_terminal_s_program_is_marked_as_it_reported_itself() {
        use adroit_model::{State as Reported, Wait as Waits};
        for (reported, marked) in [
            (
                Reported::Waiting(Waits::Permission),
                State::Waiting(Wait::Permission),
            ),
            (
                Reported::Waiting(Waits::Other("a login".into())),
                State::Waiting(Wait::Other("a login".into())),
            ),
            (Reported::Starting, State::Starting),
            (Reported::Background, State::Background),
            (Reported::Idle, State::Idle),
        ] {
            let (t, tree) = terminal(Some(reported));
            let marks = Completions::default().updated(Vec::new(), &tree, None);
            assert_eq!(marks.terminal_state(&t), Some(marked));
        }
    }

    #[test]
    fn a_removed_session_does_not_leave_a_seen_completion_behind() {
        let marks = Completions::default().updated(
            listed(&State::Done),
            &none(),
            Some(Viewed::Session(ID)),
        );
        let marks = marks.updated(Vec::new(), &none(), None);
        assert_eq!(marks, Completions::default());
    }
}
