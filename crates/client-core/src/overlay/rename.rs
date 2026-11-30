//! A session's name, or an environment's, being edited where it is shown.

use adroit_model::EnvironmentId;

use crate::chrome::status_line;
use crate::content::Tab;
use crate::effect::Effect;
use crate::state::ViewState;
use crate::tree::nav::Item;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Sidebar,
    Tab,
    /// An environment's heading in the tree, which names the environment
    /// itself.
    Heading,
}

/// A session or an environment being renamed, and the name typed for it so
/// far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rename {
    /// The environment the session runs in, or the one renamed.
    pub environment: EnvironmentId,
    /// The session's id; empty for an environment.
    pub id: String,
    /// What it is called now.
    pub was: String,
    pub text: String,
    pub place: Place,
}

impl Rename {
    /// Start renaming the session `id` of `environment`, called `name` now,
    /// with its name to change.
    pub fn of(environment: &EnvironmentId, id: &str, name: &str, place: Place) -> Self {
        Self {
            environment: environment.clone(),
            id: id.to_string(),
            was: name.to_string(),
            text: name.to_string(),
            place,
        }
    }

    /// Start renaming `environment`, called `name` now, on its heading.
    pub fn of_environment(environment: &EnvironmentId, name: &str) -> Self {
        Self {
            environment: environment.clone(),
            id: String::new(),
            was: name.to_string(),
            text: name.to_string(),
            place: Place::Heading,
        }
    }

    pub fn is_for(&self, environment: &EnvironmentId, id: &str, place: Place) -> bool {
        self.environment == *environment && self.id == id && self.place == place
    }

    pub fn take(
        editing: &mut Option<Self>,
        environment: &EnvironmentId,
        id: &str,
        place: Place,
    ) -> Option<Self> {
        if editing
            .as_ref()
            .is_some_and(|r| r.is_for(environment, id, place))
        {
            editing.take()
        } else {
            None
        }
    }

    /// The new name typed. `None` when there is none.
    pub fn name(&self) -> Option<String> {
        let name = self.text.trim();
        (!name.is_empty() && name != self.was).then(|| name.to_string())
    }
}

/// Start typing a new name for the session `id` of `environment` where
/// `place` shows it, or for `environment` itself on its heading.
pub(crate) fn start_rename(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    place: Place,
) -> Vec<Effect> {
    if place == Place::Heading {
        let name = state.hosts.name(environment);
        state.overlays.rename = Some(Rename::of_environment(environment, &name));
        return Vec::new();
    }
    if let Some(driven) = state.driven.get(environment, id) {
        let name = driven.title();
        state.overlays.rename = Some(Rename::of(environment, id, &name, place));
    }
    Vec::new()
}

/// The name typed so far in the field for `id` of `environment` where
/// `place` shows it.
pub(crate) fn type_name(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    place: Place,
    text: String,
) -> Vec<Effect> {
    if let Some(r) = state
        .overlays
        .rename
        .as_mut()
        .filter(|r| r.is_for(environment, id, place))
    {
        r.text = text;
    }
    Vec::new()
}

/// The field for `id` of `environment` where `place` shows it left, the
/// name typed kept or given up; an older field leaving takes nothing from a
/// newer one. A session is not given a name another session of its
/// environment has.
pub(crate) fn end_rename(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    place: Place,
    commit: bool,
) -> Vec<Effect> {
    match Rename::take(&mut state.overlays.rename, environment, id, place) {
        Some(r) if commit && r.place == Place::Heading => r
            .name()
            .map(|name| Effect::RenameEnvironment {
                environment: r.environment,
                name,
            })
            .into_iter()
            .collect(),
        Some(r) if commit => match r.name() {
            Some(name)
                if state
                    .driven
                    .of(&r.environment)
                    .any(|d| d.summary.id != r.id && d.title() == name) =>
            {
                status_line::notice(
                    &mut state.chrome.status,
                    format!("Another session is called {name} already"),
                )
            }
            Some(name) => vec![crate::driven::rename(r.environment, r.id, name)],
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// A name being typed goes when its row or its tab is no longer shown.
pub(crate) fn keep_rename(state: &mut ViewState) {
    let Some(r) = &state.overlays.rename else {
        return;
    };
    let shown = match r.place {
        Place::Sidebar => state.chrome.panels.layout.show_sidebar
            && state.tree.rows().iter().any(
                |item| matches!(item.own(), Item::Driven(e, _, id) | Item::Waiting(e, id) if *e == r.environment && *id == r.id),
            ),
        Place::Heading => {
            state.chrome.panels.layout.show_sidebar
                && state
                    .tree
                    .rows()
                    .contains(&Item::Environment(r.environment.clone()))
        }
        Place::Tab => state
            .content
            .windows
            .tabs()
            .iter()
            .any(|t| matches!(&t.focused().shows, Tab::Driven(e, id) if *e == r.environment && *id == r.id)),
    };
    if !shown {
        state.overlays.rename = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> EnvironmentId {
        EnvironmentId::new("here")
    }

    #[test]
    fn an_environment_is_renamed_on_its_heading_from_the_name_it_has() {
        let mut r = Rename::of_environment(&here(), "Work box");
        assert!(r.is_for(&here(), "", Place::Heading));
        assert!(!r.is_for(&here(), "", Place::Sidebar));
        assert_eq!(r.name(), None);
        r.text = " GPU box ".into();
        assert_eq!(r.name().as_deref(), Some("GPU box"));
    }

    #[test]
    fn only_the_name_and_surface_that_started_editing_hold_the_input() {
        let rename = Rename::of(&here(), "a", "api", Place::Tab);
        assert!(rename.is_for(&here(), "a", Place::Tab));
        assert!(!rename.is_for(&EnvironmentId::new("there"), "a", Place::Tab));
        assert!(!rename.is_for(&here(), "a", Place::Sidebar));
        assert!(!rename.is_for(&here(), "other", Place::Tab));
    }

    #[test]
    fn finishing_an_old_field_cannot_submit_or_cancel_a_new_one() {
        let mut editing = Some(Rename::of(&here(), "a", "api", Place::Tab));
        assert!(Rename::take(&mut editing, &here(), "a", Place::Sidebar).is_none());
        assert!(editing.is_some());
        assert!(Rename::take(&mut editing, &here(), "other", Place::Tab).is_none());
        assert!(Rename::take(&mut editing, &here(), "a", Place::Tab).is_some());
        assert!(Rename::take(&mut editing, &here(), "a", Place::Tab).is_none());
    }

    #[test]
    fn it_starts_from_the_name_shown_and_takes_the_one_typed() {
        let mut r = Rename::of(&here(), "a", "api-fix", Place::Sidebar);
        assert_eq!(r.text, "api-fix");
        r.text = " ログイン修正 ".into();
        assert_eq!(r.name().as_deref(), Some("ログイン修正"));
    }

    #[test]
    fn an_empty_or_unchanged_name_is_no_new_name() {
        let mut r = Rename::of(&here(), "a", "api", Place::Sidebar);
        assert_eq!(r.name(), None);
        r.text = " api ".into();
        assert_eq!(r.name(), None);
        r.text = "  ".into();
        assert_eq!(r.name(), None);
    }
}
