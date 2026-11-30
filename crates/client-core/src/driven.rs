//! The sessions a server drives through their agents' protocols, as the
//! window holds them: each as the server lists it, its conversation as its
//! events leave it, the console's keys over it, and the agent's own TUI it
//! may be opened in for a while.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use adroit_model::profile::ProfileId;
use adroit_model::{
    Agent, AgentPermissions, EnvironmentId, Key, MessageId, SessionCode, SessionId,
};
use adroit_protocol::{
    Delivery, Reply, SessionReply, SessionRequest, SessionSummary, SessionsReply,
};

use crate::chrome::status_line;
use crate::content::Tab;
use crate::conversation::{Conversation, Did, Keys};
use crate::effect::Effect;
use crate::state::ViewState;

/// Every session the servers of the window's environments drive.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrivenView {
    each: BTreeMap<EnvironmentId, BTreeMap<String, Driven>>,
    /// Counts the changes to what is listed, or to how a session listed
    /// stands, which the tree is built anew for.
    pub listed: u64,
    /// The sessions told of as waiting, by their environment, and the
    /// environments whose sessions were first looked at: those listed then
    /// were not seen to start waiting.
    told_waiting: BTreeMap<EnvironmentId, BTreeSet<String>>,
}

/// One session a server drives.
#[derive(Debug, Clone, PartialEq)]
pub struct Driven {
    pub summary: SessionSummary,
    pub conversation: Conversation,
    pub keys: Keys,
    /// Its events are asked for on the connection the link has now.
    pub followed: bool,
    /// Every event its log held when they were asked for has arrived.
    pub caught_up: bool,
    pub tui: Option<Tui>,
    /// The line being typed at the foot of its console.
    pub line: Option<Line>,
    /// The prompt sent to it and not answered yet, by its request.
    pub sending: Option<String>,
}

/// How far the session is in being opened in its agent's own TUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tui {
    /// The server was asked for the command, by this request.
    Asked(String),
    /// The command is being started in a terminal.
    Starting,
    /// It runs in the terminal by this id.
    Open(u128),
}

/// A line typed at the foot of the console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A search, as typed so far.
    Search(String),
    /// The text answering the ask `ask`, as typed so far.
    Input { ask: String, text: String },
}

impl Driven {
    fn new(summary: SessionSummary) -> Self {
        Self {
            summary,
            conversation: Conversation::default(),
            keys: Keys::default(),
            followed: false,
            caught_up: false,
            tui: None,
            line: None,
            sending: None,
        }
    }

    /// Whether a turn is in flight.
    pub fn working(&self) -> bool {
        self.conversation.is_working() || self.summary.working
    }

    /// Whether an ask waits on the user.
    pub fn waiting(&self) -> bool {
        !self.conversation.open_asks().is_empty() || self.summary.waiting
    }

    /// How it stands, as the window marks a session: waiting before working,
    /// and done once its driver ended.
    pub fn state(&self) -> crate::attention::State {
        use crate::attention::{State, Wait};
        let asks = self.conversation.open_asks();
        match () {
            _ if self.waiting() => State::Waiting(match asks.values().next() {
                Some(adroit_protocol::Question::Permission { .. }) => Wait::Permission,
                _ => Wait::Input,
            }),
            _ if self.working() => State::Working,
            _ if !self.summary.running => State::Done,
            _ => State::Idle,
        }
    }

    /// The agent it runs, none for one this window does not know.
    pub fn agent(&self) -> Option<Agent> {
        Agent::parse(&self.summary.agent)
    }

    /// The profile it runs under: the one its server names, or else its
    /// agent's own.
    pub fn profile(&self) -> Option<ProfileId> {
        match &self.summary.profile {
            Some(profile) => profile.parse().ok(),
            None => self.agent().map(ProfileId::builtin),
        }
    }

    /// The code other sessions and the user's commands name it by.
    pub fn code(&self) -> Option<SessionCode> {
        self.summary.code.as_deref()?.parse().ok()
    }

    /// The code of the session that started it, none for one the user
    /// started.
    pub fn parent(&self) -> Option<SessionCode> {
        self.summary.parent.as_deref()?.parse().ok()
    }

    /// What it waits on the user for, as the window says it, while it waits.
    pub fn waits_for(&self) -> Option<String> {
        match self.state() {
            crate::attention::State::Waiting(wait) => Some(wait.to_string()),
            _ => None,
        }
    }

    /// What the session is called: its name, or else its agent.
    pub fn title(&self) -> String {
        self.summary
            .name
            .clone()
            .unwrap_or_else(|| self.summary.agent.clone())
    }
}

impl DrivenView {
    pub fn get(&self, environment: &EnvironmentId, id: &str) -> Option<&Driven> {
        self.each.get(environment)?.get(id)
    }

    fn get_mut(&mut self, environment: &EnvironmentId, id: &str) -> Option<&mut Driven> {
        self.each.get_mut(environment)?.get_mut(id)
    }

    /// The sessions of `environment`, in the order of their ids.
    pub fn of(&self, environment: &EnvironmentId) -> impl Iterator<Item = &Driven> {
        self.each
            .get(environment)
            .into_iter()
            .flat_map(|s| s.values())
    }

    /// The sessions of `environment` working in `worktree`, the innermost
    /// of `worktrees` their folder is in.
    pub fn in_worktree<'a>(
        &'a self,
        environment: &EnvironmentId,
        worktree: &'a Path,
        worktrees: &'a [PathBuf],
    ) -> impl Iterator<Item = &'a Driven> {
        self.of(environment).filter(move |d| {
            adroit_model::innermost(worktrees.iter(), Path::new(&d.summary.dir))
                .is_some_and(|w| w == worktree)
        })
    }

    /// The sessions of `environment` whose folder is in none of
    /// `worktrees`.
    pub fn elsewhere<'a>(
        &'a self,
        environment: &EnvironmentId,
        worktrees: &'a [PathBuf],
    ) -> impl Iterator<Item = &'a Driven> {
        self.of(environment).filter(move |d| {
            adroit_model::innermost(worktrees.iter(), Path::new(&d.summary.dir)).is_none()
        })
    }

    /// Every environment whose server listed the sessions it drives.
    pub fn environments(&self) -> impl Iterator<Item = &EnvironmentId> {
        self.each.keys()
    }

    /// `environment` is no longer shown.
    pub(crate) fn forget(&mut self, environment: &EnvironmentId) {
        self.told_waiting.remove(environment);
        if self.each.remove(environment).is_some() {
            self.listed += 1;
        }
    }
}

/// A new id for a request, or for a session.
fn fresh() -> String {
    MessageId::new().to_string()
}

/// The session the focused window shows, if it is one a server drives.
fn shown(state: &ViewState) -> Option<(EnvironmentId, String)> {
    match state.content.active() {
        Some(Tab::Driven(environment, id)) => Some((environment.clone(), id.clone())),
        _ => None,
    }
}

/// What `environment`'s server said on its list of sessions. A listing
/// comes first on each connection, so every session's events are asked for
/// again; a session no longer listed is let go unless a window shows it,
/// and one the server let go of is gone with the windows that show it.
pub(crate) fn listed(
    state: &mut ViewState,
    environment: EnvironmentId,
    reply: SessionsReply,
) -> Vec<Effect> {
    if let SessionsReply::Removed { id } = &reply {
        if let Some(sessions) = state.driven.each.get_mut(&environment) {
            sessions.remove(id);
        }
        state.driven.listed += 1;
        crate::content::close_showing(
            &mut state.content,
            |tab| matches!(tab, Tab::Driven(e, i) if *e == environment && i == id),
            None,
        );
        return Vec::new();
    }
    let kept: Vec<String> = state
        .content
        .windows
        .shown()
        .into_iter()
        .filter_map(|tab| match tab {
            Tab::Driven(e, id) if *e == environment => Some(id.clone()),
            _ => None,
        })
        .collect();
    let view = &mut state.driven;
    let sessions = view.each.entry(environment).or_default();
    match reply {
        SessionsReply::Listed { sessions: listed } => {
            let mut before = std::mem::take(sessions);
            for summary in listed {
                let mut driven = before
                    .remove(&summary.id)
                    .unwrap_or_else(|| Driven::new(summary.clone()));
                driven.summary = summary;
                driven.followed = false;
                sessions.insert(driven.summary.id.clone(), driven);
            }
            for (id, mut driven) in before {
                if kept.contains(&id) {
                    driven.followed = false;
                    sessions.insert(id, driven);
                }
            }
        }
        SessionsReply::Changed { session } => match sessions.get_mut(&session.id) {
            Some(driven) => driven.summary = session,
            None => {
                sessions.insert(session.id.clone(), Driven::new(session));
            }
        },
        SessionsReply::Removed { .. } => unreachable!("let go of above"),
    }
    view.listed += 1;
    Vec::new()
}

/// What `environment`'s server said on the stream of the session `id`.
pub(crate) fn replied(
    state: &mut ViewState,
    environment: EnvironmentId,
    id: String,
    reply: SessionReply,
) -> Vec<Effect> {
    let Some(driven) = state.driven.get_mut(&environment, &id) else {
        return Vec::new();
    };
    match reply {
        SessionReply::Event(event) => {
            let was = driven.state();
            driven.conversation.apply(&event);
            if driven.state() != was {
                state.driven.listed += 1;
            }
            Vec::new()
        }
        SessionReply::CaughtUp { .. } => {
            driven.caught_up = true;
            Vec::new()
        }
        SessionReply::Truncated { .. } => {
            driven.conversation = Conversation::default();
            driven.keys = Keys::default();
            Vec::new()
        }
        SessionReply::Done { id: request } => {
            if driven.sending.as_ref() == Some(&request) {
                driven.sending = None;
                return crate::prompt::send::sent(state, true);
            }
            Vec::new()
        }
        SessionReply::Failed { id: request, error } => {
            let mut effects = Vec::new();
            if driven.tui == Some(Tui::Asked(request.clone())) {
                driven.tui = None;
            }
            if driven.sending.as_ref() == Some(&request) {
                driven.sending = None;
                effects = crate::prompt::send::sent(state, false);
            }
            effects.extend(status_line::notice(
                &mut state.chrome.status,
                format!("The session refused: {error}"),
            ));
            effects
        }
        SessionReply::Tui {
            id: request,
            dir,
            command,
        } => {
            if driven.tui != Some(Tui::Asked(request)) {
                return Vec::new();
            }
            driven.tui = Some(Tui::Starting);
            vec![Effect::RunTui {
                environment,
                session: id,
                dir: PathBuf::from(dir),
                command,
            }]
        }
    }
}

/// Every session a window shows has its events asked for, from the one
/// after the last the window has, once on each connection.
pub(crate) fn follow(state: &mut ViewState, effects: &mut Vec<Effect>) {
    let shown: Vec<(EnvironmentId, String)> = state
        .content
        .windows
        .shown()
        .into_iter()
        .filter_map(|tab| match tab {
            Tab::Driven(environment, id) => Some((environment.clone(), id.clone())),
            _ => None,
        })
        .collect();
    for (environment, id) in shown {
        if let Some(driven) = state.driven.get_mut(&environment, &id)
            && !driven.followed
        {
            driven.followed = true;
            driven.caught_up = false;
            effects.push(Effect::Follow {
                environment,
                session: id,
                from: driven.conversation.seq() + 1,
            });
        }
    }
}

/// `request` sent to the session `id`, unless it is open in its agent's
/// own TUI, which drives the conversation meanwhile.
fn send(
    state: &mut ViewState,
    environment: EnvironmentId,
    id: String,
    request: SessionRequest,
) -> Vec<Effect> {
    if state
        .driven
        .get(&environment, &id)
        .is_some_and(|d| d.tui.is_some())
    {
        return status_line::notice(
            &mut state.chrome.status,
            "The session is open in its agent's TUI; it takes nothing until that ends".into(),
        );
    }
    vec![Effect::Drive {
        environment,
        session: id,
        request,
    }]
}

/// Whether the session `id` takes nothing sent, being open in its agent's
/// own TUI.
pub fn held(state: &ViewState, environment: &EnvironmentId, id: &str) -> bool {
    state
        .driven
        .get(environment, id)
        .is_some_and(|d| d.tui.is_some())
}

/// The prompt `text` sent to the session `id` with the image files
/// `images`, its answer awaited by the prompt.
pub(crate) fn prompt(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    text: String,
    images: Vec<PathBuf>,
) -> Vec<Effect> {
    let request = fresh();
    if let Some(driven) = state.driven.get_mut(environment, id) {
        driven.sending = Some(request.clone());
    }
    let delivery = state
        .driven
        .get(environment, id)
        .is_some_and(Driven::working)
        .then_some(Delivery::Steer);
    let (environment, session) = (environment.clone(), id.to_string());
    let request = SessionRequest::Prompt {
        id: request,
        text,
        delivery,
        images: Vec::new(),
    };
    if images.is_empty() {
        return vec![Effect::Drive {
            environment,
            session,
            request,
        }];
    }
    vec![Effect::DrivePrompt {
        environment,
        session,
        request,
        images,
    }]
}

/// What a new session is started with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Starting {
    pub agent: String,
    pub dir: PathBuf,
    /// It runs in a folder of its own under the server's scratch folder.
    pub scratch: bool,
    pub name: String,
    /// The profile asked for, none for the agent's default one.
    pub profile: Option<ProfileId>,
    pub model: Option<String>,
    /// The permissions asked for, none for the profile's own.
    pub permissions: Option<AgentPermissions>,
    /// The agent's conversation it goes on with, none for a new one.
    pub resume: Option<String>,
    /// Its first prompt, with the image files sent with it; none to wait
    /// for one.
    pub prompt: Option<(String, Vec<PathBuf>)>,
}

/// A new session started as `starting` says, and the tab that shows it.
/// Started on a conversation it goes on with, it is listed as going on in
/// it at once.
pub(crate) fn start(
    state: &mut ViewState,
    environment: &EnvironmentId,
    starting: Starting,
) -> (Tab, Vec<Effect>) {
    let Starting {
        agent,
        dir,
        scratch,
        name,
        profile,
        model,
        permissions,
        resume,
        prompt: first,
    } = starting;
    let id = SessionId::new().to_string();
    let dir = dir.to_string_lossy().into_owned();
    let profile = profile.map(|p| p.as_str().to_string());
    let summary = SessionSummary {
        id: id.clone(),
        agent: agent.clone(),
        dir: dir.clone(),
        name: Some(name.clone()),
        profile: profile.clone(),
        conversation: resume.clone(),
        running: false,
        working: false,
        waiting: false,
        last: 0,
        ..Default::default()
    };
    state
        .driven
        .each
        .entry(environment.clone())
        .or_default()
        .insert(id.clone(), Driven::new(summary));
    state.driven.listed += 1;
    let mut effects = vec![Effect::Drive {
        environment: environment.clone(),
        session: id.clone(),
        request: SessionRequest::Start {
            id: fresh(),
            agent: agent.to_string(),
            dir,
            model,
            resume,
            name: Some(name),
            permission_mode: None,
            profile,
            permissions,
            scratch,
        },
    }];
    if let Some((text, images)) = first {
        effects.extend(prompt(state, environment, &id, text, images));
    }
    (Tab::Driven(environment.clone(), id), effects)
}

/// The session shown asked for the command that opens it in its agent's
/// own TUI, which it opens in only while idle.
pub(crate) fn open_tui(state: &mut ViewState) -> Vec<Effect> {
    let Some((environment, id)) = shown(state) else {
        return status_line::notice(
            &mut state.chrome.status,
            "Only a session Adroit draws from its events opens in its agent's TUI".into(),
        );
    };
    let refused = match state.driven.get(&environment, &id) {
        None => Some("The session is not listed by its server"),
        Some(d) if d.tui.is_some() => Some("The session is open in its agent's TUI already"),
        Some(d) if d.working() => {
            Some("The session opens in its agent's TUI only while it is idle")
        }
        Some(_) => None,
    };
    if let Some(refused) = refused {
        return status_line::notice(&mut state.chrome.status, refused.into());
    }
    let request = fresh();
    if let Some(driven) = state.driven.get_mut(&environment, &id) {
        driven.tui = Some(Tui::Asked(request.clone()));
    }
    vec![Effect::Drive {
        environment,
        session: id,
        request: SessionRequest::Tui { id: request },
    }]
}

/// The TUI of the session `id` runs in the terminal `terminal`.
pub(crate) fn tui_opened(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    terminal: u128,
) -> Vec<Effect> {
    if let Some(driven) = state.driven.get_mut(environment, id) {
        driven.tui = Some(Tui::Open(terminal));
    }
    Vec::new()
}

/// The TUI of the session `id` could not be started; the session goes back
/// to its driver, which the server stopped for it.
pub(crate) fn tui_failed(
    state: &mut ViewState,
    environment: EnvironmentId,
    id: String,
    error: String,
) -> Vec<Effect> {
    let mut effects = again(state, environment, &id);
    effects.extend(status_line::notice(
        &mut state.chrome.status,
        format!("The agent's TUI did not start: {error}"),
    ));
    effects
}

/// The terminal `terminal` of `environment` ended: a session open in its
/// agent's TUI there goes back to its driver.
pub(crate) fn terminal_closed(
    state: &mut ViewState,
    environment: &EnvironmentId,
    terminal: u128,
) -> Vec<Effect> {
    let id = state
        .driven
        .of(environment)
        .find(|d| d.tui == Some(Tui::Open(terminal)))
        .map(|d| d.summary.id.clone());
    match id {
        Some(id) => again(state, environment.clone(), &id),
        None => Vec::new(),
    }
}

/// The session `id` started again under its driver, in the folder and for
/// the agent it was started with: the server resumes its conversation.
fn again(state: &mut ViewState, environment: EnvironmentId, id: &str) -> Vec<Effect> {
    let Some(driven) = state.driven.get_mut(&environment, id) else {
        return Vec::new();
    };
    driven.tui = None;
    vec![Effect::Drive {
        environment,
        session: id.to_string(),
        request: SessionRequest::Start {
            id: fresh(),
            agent: driven.summary.agent.clone(),
            dir: driven.summary.dir.clone(),
            model: None,
            resume: None,
            name: None,
            permission_mode: None,
            profile: None,
            permissions: None,
            scratch: false,
        },
    }]
}

/// The turn of the session shown interrupted.
pub(crate) fn interrupt(state: &mut ViewState) -> Vec<Effect> {
    match shown(state) {
        Some((environment, id)) => send(
            state,
            environment,
            id,
            SessionRequest::Interrupt { id: fresh() },
        ),
        None => Vec::new(),
    }
}

/// The session `id` of `environment` ended; its agent keeps the
/// conversation.
pub(crate) fn stop(environment: EnvironmentId, id: String) -> Effect {
    Effect::Drive {
        environment,
        session: id,
        request: SessionRequest::Stop { id: fresh() },
    }
}

/// The session `id` of `environment`, whose driver ended, let go of.
pub(crate) fn forget(environment: EnvironmentId, id: String) -> Effect {
    Effect::Drive {
        environment,
        session: id,
        request: SessionRequest::Forget { id: fresh() },
    }
}

/// The session `id` of `environment` called `name` from now on.
pub(crate) fn rename(environment: EnvironmentId, id: String, name: String) -> Effect {
    Effect::Drive {
        environment,
        session: id,
        request: SessionRequest::Rename { id: fresh(), name },
    }
}

/// Whether the console of the session shown takes `key` before the keymap
/// does: while a line is typed at its foot, and for the keys that answer the
/// open ask under the cursor.
pub(crate) fn takes_first(state: &ViewState, key: &Key) -> bool {
    let Some((environment, id)) = shown(state) else {
        return false;
    };
    let Some(driven) = state.driven.get(&environment, &id) else {
        return false;
    };
    if driven.line.is_some() {
        return true;
    }
    let plain = !key.ctrl && !key.alt && !key.meta;
    let answers = matches!(key.key.as_str(), "a" | "A" | "d" | "i")
        || key.key.len() == 1 && key.key.chars().all(|c| c.is_ascii_digit());
    plain && answers && driven.keys.on_open_ask(&driven.conversation)
}

/// `keys` pressed in the console of the session shown, in Vim's grammar over
/// its conversation, and what they did carried out.
pub(crate) fn press(state: &mut ViewState, keys: Vec<Key>) -> Vec<Effect> {
    let Some((environment, id)) = shown(state) else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    for key in keys {
        let Some(driven) = state.driven.get_mut(&environment, &id) else {
            break;
        };
        if driven.line.is_some() {
            effects.extend(type_line(state, &environment, &id, key));
            continue;
        }
        let Some(did) = driven.keys.press(&driven.conversation, key) else {
            continue;
        };
        effects.extend(carry_out(state, &environment, &id, did));
    }
    effects
}

fn carry_out(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    did: Did,
) -> Vec<Effect> {
    let Some(driven) = state.driven.get_mut(environment, id) else {
        return Vec::new();
    };
    match did {
        Did::Yank(text) => vec![Effect::Copy {
            text,
            done: "Yanked".into(),
        }],
        Did::Search => {
            driven.line = Some(Line::Search(String::new()));
            Vec::new()
        }
        Did::Input { ask } => {
            driven.line = Some(Line::Input {
                ask,
                text: String::new(),
            });
            Vec::new()
        }
        Did::Answer { ask, reply } => answer(state, environment, id, ask, reply),
    }
}

fn answer(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    ask: String,
    reply: Reply,
) -> Vec<Effect> {
    send(
        state,
        environment.clone(),
        id.to_string(),
        SessionRequest::Answer {
            id: fresh(),
            ask,
            reply,
        },
    )
}

/// `key` typed into the line at the foot of the console: Enter takes it,
/// Escape lets it go.
fn type_line(
    state: &mut ViewState,
    environment: &EnvironmentId,
    id: &str,
    key: Key,
) -> Vec<Effect> {
    let Some(driven) = state.driven.get_mut(environment, id) else {
        return Vec::new();
    };
    let Some(line) = driven.line.as_mut() else {
        return Vec::new();
    };
    let text = match line {
        Line::Search(text) | Line::Input { text, .. } => text,
    };
    match key.key.as_str() {
        "Escape" => driven.line = None,
        "Backspace" => {
            text.pop();
        }
        "Enter" => {
            let line = driven.line.take();
            match line {
                Some(Line::Search(pattern)) => driven.keys.search(&driven.conversation, &pattern),
                Some(Line::Input { ask, text }) => {
                    return answer(state, environment, id, ask, Reply::Text { text });
                }
                None => {}
            }
        }
        "Space" if !key.ctrl && !key.meta => text.push(' '),
        typed if !key.ctrl && !key.meta && typed.chars().count() == 1 => text.push_str(typed),
        _ => {}
    }
    Vec::new()
}

/// Text typed or pasted as a whole into the line at the foot of the console
/// of the session shown, as an input method gives it; whether a line was
/// typed there to take it.
pub(crate) fn type_text(state: &mut ViewState, text: &str) -> bool {
    let Some((environment, id)) = shown(state) else {
        return false;
    };
    let Some(line) = state
        .driven
        .get_mut(&environment, &id)
        .and_then(|d| d.line.as_mut())
    else {
        return false;
    };
    match line {
        Line::Search(typed) | Line::Input { text: typed, .. } => typed.push_str(text),
    }
    true
}

/// The sessions that started waiting since they were last looked at, each by
/// its title and what it waits for, told of outside the window when the
/// settings ask for it. Those listed when the window first looked are not
/// told of: the window found them waiting.
pub(crate) fn tell_waiting(state: &mut ViewState, effects: &mut Vec<Effect>) {
    let now: BTreeMap<EnvironmentId, BTreeSet<String>> = state
        .driven
        .each
        .iter()
        .map(|(environment, sessions)| {
            let waiting = sessions
                .values()
                .filter(|d| d.waits_for().is_some())
                .map(|d| d.summary.id.clone())
                .collect();
            (environment.clone(), waiting)
        })
        .collect();
    let view = &mut state.driven;
    let before = std::mem::replace(&mut view.told_waiting, now.clone());
    let newly: Vec<(String, String)> = now
        .iter()
        .filter_map(|(environment, ids)| Some((environment, ids, before.get(environment)?)))
        .flat_map(|(environment, ids, was)| {
            ids.difference(was)
                .filter_map(|id| view.get(environment, id))
                .filter_map(|d| Some((d.title(), d.waits_for()?)))
                .collect::<Vec<_>>()
        })
        .collect();
    if !newly.is_empty() && state.config.settings.notify_waiting {
        effects.push(Effect::NotifyWaiting(newly));
    }
}
