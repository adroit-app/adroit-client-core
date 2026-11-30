//! Completions acknowledged in this window, separate from reported state.

use std::collections::HashSet;

use adroit_model::{State, TerminalSession, Tree};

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
            .filter(|t| t.state == Some(State::Done))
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
    pub fn terminal_state<'a>(&self, terminal: &'a TerminalSession) -> Option<&'a State> {
        match &terminal.state {
            Some(State::Done) if self.seen_terminals.contains(&terminal.id) => Some(&State::Idle),
            state => state.as_ref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use adroit_model::testing;
    use adroit_model::{Agent, State, Wait};

    fn session(agent: Agent, state: State) -> adroit_model::Session {
        testing::session("review")
            .cwd("/project")
            .agent(agent)
            .state(state)
            .build()
    }

    fn listed(session: &adroit_model::Session) -> Vec<(String, State)> {
        vec![(session.id.clone(), session.state.clone())]
    }

    fn none() -> adroit_model::Tree {
        adroit_model::Tree::default()
    }

    #[test]
    fn an_unviewed_completion_keeps_its_check_for_either_agent() {
        for agent in Agent::ALL {
            let s = session(agent, State::Done);
            let marks = Completions::default().updated(listed(&s), &none(), None);
            assert_eq!(marks.state(&s.id, &s.state), &State::Done);
        }
    }

    #[test]
    fn viewing_a_completion_clears_its_check_across_refreshes_and_tab_switches() {
        for agent in Agent::ALL {
            let s = session(agent, State::Done);
            let marks =
                Completions::default().updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
            assert_eq!(marks.state(&s.id, &s.state), &State::Idle);
            let marks = marks.updated(
                listed(&s),
                &none(),
                Some(Viewed::Session("another-session")),
            );
            assert_eq!(marks.state(&s.id, &s.state), &State::Idle);
            assert_eq!(s.state, State::Done);
        }
    }

    #[test]
    fn a_new_turn_completed_out_of_view_gets_a_new_check() {
        let mut s = session(Agent::Claude, State::Done);
        let marks =
            Completions::default().updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
        s.state = State::Working;
        let marks = marks.updated(listed(&s), &none(), None);
        assert_eq!(marks.state(&s.id, &s.state), &State::Working);
        s.state = State::Done;
        let marks = marks.updated(listed(&s), &none(), None);
        assert_eq!(marks.state(&s.id, &s.state), &State::Done);
    }

    #[test]
    fn a_completion_already_on_screen_is_seen() {
        let mut s = session(Agent::Codex, State::Working);
        let marks =
            Completions::default().updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
        s.state = State::Done;
        let marks = marks.updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
        assert_eq!(marks.state(&s.id, &s.state), &State::Idle);
    }

    #[test]
    fn viewing_does_not_clear_work_waiting_or_failure() {
        for state in [
            State::Idle,
            State::Working,
            State::Waiting(Wait::Permission),
            State::Failed,
        ] {
            let s = session(Agent::Claude, state.clone());
            let marks =
                Completions::default().updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
            assert_eq!(marks.state(&s.id, &s.state), &state);
        }
    }

    fn terminal(state: Option<State>) -> (adroit_model::TerminalSession, adroit_model::Tree) {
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
        let (t, tree) = terminal(Some(State::Done));
        let marks = Completions::default().updated(Vec::new(), &tree, None);
        assert_eq!(marks.terminal_state(&t), Some(&State::Done));
        let marks = marks.updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
        assert_eq!(marks.terminal_state(&t), Some(&State::Idle));
        let marks = marks.updated(Vec::new(), &tree, None);
        assert_eq!(marks.terminal_state(&t), Some(&State::Idle));
    }

    #[test]
    fn a_terminal_whose_program_reports_nothing_has_no_state() {
        let (t, tree) = terminal(None);
        let marks = Completions::default().updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
        assert_eq!(marks.terminal_state(&t), None);
    }

    #[test]
    fn viewing_a_terminal_does_not_clear_its_work_or_failure() {
        for state in [State::Working, State::Waiting(Wait::Input), State::Failed] {
            let (t, tree) = terminal(Some(state.clone()));
            let marks =
                Completions::default().updated(Vec::new(), &tree, Some(Viewed::Terminal(7)));
            assert_eq!(marks.terminal_state(&t), Some(&state));
        }
    }

    #[test]
    fn a_removed_session_does_not_leave_a_seen_completion_behind() {
        let s = session(Agent::Claude, State::Done);
        let marks =
            Completions::default().updated(listed(&s), &none(), Some(Viewed::Session(&s.id)));
        let marks = marks.updated(Vec::new(), &none(), None);
        assert_eq!(marks, Completions::default());
    }
}
