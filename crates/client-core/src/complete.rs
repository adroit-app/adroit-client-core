//! What `@` in the prompt offers, and where `/` finds the commands it
//! offers.

use std::path::{Path, PathBuf};

use adroit_model::Tree;

use crate::content::Tab;
use crate::driven::Driven;
use crate::tree::Place;

/// What `@` offers: a word, and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub word: String,
    pub kind: &'static str,
}

impl Offer {
    pub fn session(name: impl Into<String>) -> Self {
        Self {
            word: name.into(),
            kind: "session",
        }
    }

    pub fn file(path: impl Into<String>) -> Self {
        Self {
            word: path.into(),
            kind: "file",
        }
    }
}

/// The sessions to talk to among `sessions`, those of the open workspace
/// first, then the files of the open worktree.
pub fn candidates(
    tree: &Tree,
    sessions: &[&Driven],
    place: Option<&Place>,
    files: &[String],
) -> Vec<Offer> {
    // Told by its root: two repositories of one name are two workspaces.
    let here = place
        .and_then(|p| tree.workspace_of(&p.worktree))
        .map(|ws| ws.root.clone());
    let worktrees: Vec<PathBuf> = tree.worktrees().map(|w| w.worktree.path.clone()).collect();
    let root_of = |d: &Driven| {
        adroit_model::innermost(worktrees.iter(), Path::new(&d.summary.dir))
            .and_then(|w| tree.workspace_of(w))
            .map(|ws| ws.root.clone())
    };
    let (near, far): (Vec<&Driven>, Vec<&Driven>) = sessions
        .iter()
        .copied()
        .partition(|d| here.is_some() && root_of(d) == here);
    near.into_iter()
        .chain(far)
        .map(|d| Offer::session(d.title()))
        .chain(files.iter().cloned().map(Offer::file))
        .collect()
}

/// The directory whose commands the host reads for `/` while `tab` is
/// shown, or the open worktree with no tab: where its session would start.
/// A session the server drives says its own commands; a shell or a viewer
/// takes none.
pub fn commands_dir(tab: Option<&Tab>, place: Option<&Place>) -> Option<PathBuf> {
    match tab {
        Some(Tab::Draft { worktree, .. }) => Some(worktree.clone()),
        Some(
            Tab::Driven(_, _)
            | Tab::Terminal(_, _)
            | Tab::Viewer(_, _)
            | Tab::Editor(_, _)
            | Tab::GitHub { .. },
        ) => None,
        None => place.map(|p| p.worktree.clone()),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{driven, here};
    use adroit_model::testing;

    use super::*;

    /// A window whose server drives `sessions`.
    fn driving(sessions: Vec<crate::testing::DrivenBuilder>) -> crate::state::ViewState {
        let mut state = crate::state::ViewState::default();
        crate::update::step(&mut state, crate::testing::drives(sessions));
        state
    }

    #[test]
    fn the_open_workspace_s_sessions_come_before_the_others_and_files_last() {
        let x = "/api/.claude/worktrees/x";
        let tree = testing::tree()
            .terminal(testing::shell(1, x))
            .checkout(x, "/api", "x")
            .build();
        let state = driving(vec![
            driven("scratch").dir("/tmp").name("scratch"),
            driven("fix").dir(x).name("fix"),
        ]);
        let sessions: Vec<&Driven> = state.driven.of(&here()).collect();
        let place = Place::at(&here(), "/api");
        assert_eq!(
            candidates(&tree, &sessions, Some(&place), &["src/lib.rs".into()]),
            vec![
                Offer::session("fix"),
                Offer::session("scratch"),
                Offer::file("src/lib.rs"),
            ]
        );
    }

    #[test]
    fn a_workspace_of_the_same_name_elsewhere_is_not_the_open_one() {
        let tree = testing::tree()
            .terminal(testing::shell(1, "/a/api"))
            .terminal(testing::shell(2, "/b/api"))
            .build();
        let state = driving(vec![
            driven("a").dir("/a/api").name("there"),
            driven("b").dir("/b/api").name("here"),
        ]);
        let sessions: Vec<&Driven> = state.driven.of(&here()).collect();
        let place = Place::at(&here(), "/b/api");
        let got: Vec<_> = candidates(&tree, &sessions, Some(&place), &[])
            .into_iter()
            .map(|c| c.word)
            .collect();
        assert_eq!(got, vec!["here".to_string(), "there".to_string()]);
    }

    #[test]
    fn a_draft_s_commands_are_those_of_its_worktree() {
        let tab = Tab::draft(here(), "/api");
        assert_eq!(commands_dir(Some(&tab), None), Some(PathBuf::from("/api")));
    }

    #[test]
    fn with_nothing_shown_the_commands_are_those_of_the_open_worktree() {
        let place = Place::at(&here(), "/api");
        assert_eq!(
            commands_dir(None, Some(&place)),
            Some(PathBuf::from("/api"))
        );
    }

    #[test]
    fn a_shell_takes_no_commands() {
        let place = Place::at(&here(), "/api");
        assert_eq!(
            commands_dir(Some(&Tab::Terminal(here(), 1)), Some(&place)),
            None
        );
    }
}
