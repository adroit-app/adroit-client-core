//! What a thing a window shows is called on its tab and its window.

use std::path::Path;

use adroit_model::{SessionCode, TerminalSession};

use super::Tab;
use crate::driven::DrivenView;

/// The last part of `path`, as a file is called.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// What `thing` is called in a tab and on its windows, a session the server
/// drives as `driven` lists it, or by its id while it lists none.
pub fn thing_name(terminals: &[TerminalSession], driven: &DrivenView, thing: &Tab) -> String {
    match thing {
        Tab::Driven(environment, id) => driven
            .get(environment, id)
            .map_or_else(|| id.clone(), crate::driven::Driven::title),
        Tab::Terminal(_, id) => terminals
            .iter()
            .find(|s| s.id == *id)
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        Tab::Draft { .. } => "new session".into(),
        Tab::Viewer(_, path) | Tab::Editor(_, path) => file_name(path),
        Tab::GitHub { number, .. } => format!("#{number}"),
    }
}

/// The code the session `thing` shows keeps, for a tab that shows a session
/// that has one.
pub fn thing_code(driven: &DrivenView, thing: &Tab) -> Option<SessionCode> {
    match thing {
        Tab::Driven(environment, id) => driven.get(environment, id)?.code(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{driven, drives, here};
    use adroit_model::testing;

    use super::*;

    #[test]
    fn a_thing_is_called_by_its_session_s_shell_s_or_file_s_name() {
        let mut state = crate::state::ViewState::default();
        crate::update::step(&mut state, drives([driven("a").name("fix")]));
        let shell = TerminalSession {
            name: "zsh".into(),
            ..testing::shell(7, "/r")
        };
        // (thing, its name)
        let cases = [
            (Tab::Driven(here(), "a".into()), "fix"),
            (Tab::Driven(here(), "gone".into()), "gone"),
            (Tab::Terminal(here(), 7), "zsh"),
            (Tab::Terminal(here(), 8), ""),
            (Tab::draft(here(), "/r"), "new session"),
            (Tab::Viewer(here(), "/r/src/a.rs".into()), "a.rs"),
        ];
        for (thing, want) in cases {
            assert_eq!(
                thing_name(std::slice::from_ref(&shell), &state.driven, &thing),
                want,
                "{thing:?}"
            );
        }
    }

    #[test]
    fn a_tab_shows_the_code_of_the_session_it_shows_and_nothing_else_has_one() {
        let mut state = crate::state::ViewState::default();
        crate::update::step(&mut state, drives([driven("a").code("k7f3"), driven("b")]));
        let code = |thing| thing_code(&state.driven, &thing).map(|c| c.to_string());

        assert_eq!(
            code(Tab::Driven(here(), "a".into())).as_deref(),
            Some("k7f3")
        );
        assert_eq!(code(Tab::Driven(here(), "b".into())), None);
        assert_eq!(code(Tab::Driven(here(), "gone".into())), None);
        assert_eq!(code(Tab::Terminal(here(), 7)), None);
    }
}
