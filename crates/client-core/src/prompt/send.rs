//! Sending what is written: taken from the prompt, refused with a word to
//! the user when it cannot go where it was written for, and put back when it
//! could not be sent.

use std::path::PathBuf;

use adroit_model::Agent;

use crate::chrome::status_line;
use crate::content::{Tab, shows_prompt};
use crate::effect::Effect;
use crate::state::ViewState;
use adroit_model::naming::{fresh_name, label_from, named};

/// A prompt on its way.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sending {
    /// Taken from the prompt, which has not answered yet.
    Taking,
    /// Handed to the window to send, and put back should it fail.
    Handed(Taken),
}

/// What was taken from the prompt, as the window found it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Taken {
    /// The tab it was written for.
    pub tab: Option<Tab>,
    pub text: String,
    pub images: Vec<PathBuf>,
    /// The agent it goes to.
    pub agent: Agent,
}

/// Send what is written, unless a prompt is on its way already or the
/// focused window shows no prompt.
pub(crate) fn send(state: &mut ViewState) -> Vec<Effect> {
    if state.prompt.sending.is_some() || !shows_prompt(state.content.active()) {
        return Vec::new();
    }
    state.prompt.sending = Some(Sending::Taking);
    vec![Effect::TakePrompt]
}

/// The prompt held nothing to send.
pub(crate) fn nothing_taken(state: &mut ViewState) -> Vec<Effect> {
    state.prompt.sending = None;
    Vec::new()
}

/// `notice` said, and `taken` put back.
fn refuse(state: &mut ViewState, notice: &str, taken: Taken) -> Vec<Effect> {
    state.prompt.sending = None;
    let mut effects = status_line::notice(&mut state.chrome.status, notice.into());
    effects.push(restore(taken));
    effects
}

/// What was taken goes where it was written for: the session it was
/// written for, or a new session from its draft.
pub(crate) fn taken(state: &mut ViewState, taken: Taken) -> Vec<Effect> {
    let has_images = !taken.images.is_empty();
    match taken.tab.clone() {
        Some(Tab::Driven(environment, id)) => {
            if crate::driven::held(state, &environment, &id) {
                return refuse(
                    state,
                    "The session is open in its agent's TUI; your message waits here",
                    taken,
                );
            }
            state.prompt.sending = Some(Sending::Handed(taken.clone()));
            crate::driven::prompt(state, &environment, &id, taken.text, taken.images)
        }
        Some(Tab::Draft { .. })
            if named(&taken.text).0.is_some()
                && named(&taken.text).1.trim().is_empty()
                && !has_images =>
        {
            refuse(
                state,
                "Write what the session is to do below its name",
                taken,
            )
        }
        Some(draft @ Tab::Draft { .. }) => start(state, draft, taken),
        Some(Tab::Terminal(_, _) | Tab::Viewer(_, _) | Tab::Editor(_, _) | Tab::GitHub { .. })
        | None => {
            state.prompt.sending = None;
            vec![restore(taken)]
        }
    }
}

/// A session started from `draft` with `taken` its first prompt, under the
/// draft's profile and options, called by the name given above the prompt
/// or one made from it that no other session of its environment has.
fn start(state: &mut ViewState, draft: Tab, taken: Taken) -> Vec<Effect> {
    let Tab::Draft {
        environment,
        worktree,
        ..
    } = &draft
    else {
        unreachable!("started from a draft")
    };
    let (environment, worktree) = (environment.clone(), worktree.clone());
    let (given, text) = named(&taken.text);
    let name = {
        let label = given.unwrap_or_else(|| label_from(&text));
        let names: Vec<&str> = state
            .driven
            .of(&environment)
            .filter_map(|d| d.summary.name.as_deref())
            .collect();
        fresh_name(&label, &names)
    };
    let options = state
        .content
        .drafts
        .options
        .get(&draft)
        .cloned()
        .unwrap_or_default();
    let agent = crate::content::agent_of(state, Some(&draft));
    // What the server takes when nothing is asked is the agent's default
    // profile and that profile's own permissions, so only a choice that
    // differs is asked for.
    let profile = Some(crate::content::profile_of(state, Some(&draft)))
        .filter(|p| *p != state.config.settings.profile_of(agent).id);
    let permissions =
        Some(options.permissions).filter(|p| *p != adroit_model::AgentPermissions::Default);
    let starting = crate::driven::Starting {
        agent: agent.key().to_string(),
        scratch: worktree == crate::picker::scratch_of(state, &environment),
        dir: worktree,
        name,
        profile,
        model: options.model,
        permissions,
        resume: None,
        prompt: Some((text, taken.images.clone())),
    };
    state.prompt.sending = Some(Sending::Handed(taken));
    let (tab, mut effects) = crate::driven::start(state, &environment, starting);
    effects.extend(crate::content::replace(&mut state.content, &draft, tab));
    effects
}

/// The prompt handed to the window went, or did not: one that did not is
/// put back where it was written for.
pub(crate) fn sent(state: &mut ViewState, ok: bool) -> Vec<Effect> {
    let Some(Sending::Handed(taken)) = state.prompt.sending.take() else {
        return Vec::new();
    };
    if ok {
        vec![Effect::PromptSent]
    } else {
        vec![restore(taken)]
    }
}

pub(crate) fn retained(state: &mut ViewState) -> Vec<Effect> {
    state.prompt.sending = None;
    Vec::new()
}

fn restore(taken: Taken) -> Effect {
    Effect::PromptRestore {
        tab: taken.tab,
        text: taken.text,
        images: taken.images,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::Msg;
    use crate::update::step;

    #[test]
    fn a_prompt_kept_in_place_is_not_appended_again_when_its_send_is_retained() {
        let mut state = ViewState::default();
        state.prompt.sending = Some(Sending::Handed(Taken {
            text: "original".into(),
            ..Default::default()
        }));
        let effects = step(&mut state, Msg::PromptRetained);
        assert!(state.prompt.sending.is_none());
        assert!(
            effects.is_empty(),
            "retaining must not restore a duplicate: {effects:?}"
        );
    }
}
