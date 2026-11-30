//! What a listing of the work means for what the window shows: looked at
//! each time a host lists it anew.

use std::collections::BTreeSet;

use adroit_model::EnvironmentId;
use adroit_protocol::Listed;

use super::{Content, Kept, Tab, from_kept};
use crate::driven::DrivenView;
use crate::effect::Effect;
use crate::host::Hosts;
use crate::state::ViewState;
use crate::tree::Place;

/// The content as the window last closed, coming back environment by
/// environment as each one's host first lists its sessions.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Restore {
    kept: Kept<String>,
    /// The environments whose listing the content came back with.
    listed: BTreeSet<EnvironmentId>,
    /// The windows as they last came back, so a change made since tells
    /// that the content is no longer the one kept.
    made: Option<Content<Tab>>,
}

impl Restore {
    pub(crate) fn new(kept: Kept<String>) -> Self {
        Self {
            kept,
            listed: BTreeSet::new(),
            made: None,
        }
    }

    /// What to keep for the next run while the windows are as they came
    /// back, or nothing came back yet and none is open: the content kept,
    /// tabs of environments not listed yet with it.
    pub(crate) fn kept_while_unchanged(&self, windows: &Content<Tab>) -> Option<&Kept<String>> {
        self.unchanged(windows).then_some(&self.kept)
    }

    /// Whether `windows` are as the content last came back, or empty before
    /// any came back.
    fn unchanged(&self, windows: &Content<Tab>) -> bool {
        self.made
            .as_ref()
            .map_or(windows.is_empty(), |made| made == windows)
    }

    /// Whether the kept content has a tab of a session `environment`'s server
    /// drives, `window`'s for a tab kept without one.
    fn drives_in(&self, environment: &EnvironmentId, window: &EnvironmentId) -> bool {
        Content::from_kept(self.kept.clone(), Some)
            .shown()
            .into_iter()
            .filter_map(|name| from_kept(name, window))
            .any(|tab| matches!(&tab, Tab::Driven(e, _) if e == environment))
    }

    /// The environments the kept content has a tab of, `window`'s for a tab
    /// kept without one.
    fn environments(&self, window: &EnvironmentId) -> BTreeSet<EnvironmentId> {
        Content::from_kept(self.kept.clone(), Some)
            .shown()
            .into_iter()
            .filter_map(|name| from_kept(name, window))
            .map(|tab| tab.environment().clone())
            .collect()
    }
}

/// Every environment's listing looked at anew, when it changed since it
/// last was.
pub(crate) fn listed(state: &mut ViewState) -> Vec<Effect> {
    let environments: Vec<EnvironmentId> = state.hosts.each().map(|(e, _)| e.clone()).collect();
    let mut effects = Vec::new();
    for environment in environments {
        effects.extend(listed_in(state, &environment));
        // The sessions a server drives are listed apart from the work, and
        // a tab of one comes back only once they are.
        let listed = state
            .hosts
            .work(&environment)
            .is_some_and(|w| w.tree.listed.is_some());
        let waits_for_sessions = state.content.restore.as_ref().is_some_and(|r| {
            r.drives_in(&environment, &state.hosts.environment)
                && state.driven.environments().all(|e| *e != environment)
        });
        if listed && !waits_for_sessions {
            restore_listed(state, &environment);
        }
    }

    effects
}

/// The tab that stands for `tab` now, in what `listed` lists: the terminal
/// brought back for the one the terminal host took with it.
fn successor(listed: &Listed, tab: &Tab) -> Option<Tab> {
    match tab {
        Tab::Terminal(environment, id) => {
            let old = adroit_model::daemon::hex(*id);
            listed
                .terminals
                .iter()
                .find(|t| t.restored_from.as_deref() == Some(old.as_str()))
                .map(|t| Tab::Terminal(environment.clone(), t.id))
        }
        Tab::Driven(_, _)
        | Tab::Draft { .. }
        | Tab::Viewer(_, _)
        | Tab::Editor(_, _)
        | Tab::GitHub { .. } => None,
    }
}

/// Whether `tab` shows what the terminal host took with it, waiting in its
/// environment's listing to be brought back.
pub fn waits_to_come_back(hosts: &Hosts, tab: &Tab) -> bool {
    hosts
        .work(tab.environment())
        .and_then(|w| w.tree.listed.as_deref())
        .is_some_and(|listed| waits(listed, tab))
}

/// Whether `tab` shows what the terminal host took with it, waiting in
/// `listed` to be brought back.
fn waits(listed: &Listed, tab: &Tab) -> bool {
    match tab {
        Tab::Terminal(_, id) => {
            let id = adroit_model::daemon::hex(*id);
            listed.interrupted.iter().any(|i| i.id == id)
        }
        Tab::Driven(_, _)
        | Tab::Draft { .. }
        | Tab::Viewer(_, _)
        | Tab::Editor(_, _)
        | Tab::GitHub { .. } => false,
    }
}

/// Where `tab` is in what `hosts` list, or `driven` for a session a server
/// drives; none for a tab nothing listed shows.
fn listed_at(hosts: &Hosts, driven: &DrivenView, tab: &Tab) -> Option<Place> {
    let listed = hosts
        .work(tab.environment())
        .and_then(|w| w.tree.listed.as_deref())?;
    match tab {
        Tab::Driven(environment, id) => driven
            .get(environment, id)
            .map(|shown| super::place_of_driven(&listed.tree, environment, shown)),

        Tab::Terminal(environment, id) => listed
            .terminals
            .iter()
            .find(|s| s.id == *id)
            .map(|s| Place::at(environment, s.cwd.clone())),
        Tab::Draft { .. } | Tab::Viewer(_, _) | Tab::Editor(_, _) | Tab::GitHub { .. } => None,
    }
}

/// `environment`'s listing looked at anew, when it changed since it last
/// was.
fn listed_in(state: &mut ViewState, environment: &EnvironmentId) -> Vec<Effect> {
    let Some(work) = state.hosts.work(environment) else {
        return Vec::new();
    };
    let Some(now) = work.tree.listed.as_deref() else {
        return Vec::new();
    };
    let view = &mut state.content;
    // What was brought back takes the tabs of what it stands for, in place.
    for tab in view
        .windows
        .shown()
        .into_iter()
        .cloned()
        .collect::<Vec<_>>()
    {
        if tab.environment() == environment
            && let Some(next) = successor(now, &tab)
        {
            super::replace(view, &tab, next);
        }
    }
    let looked = view.looked.get(environment);
    let seen = looked.is_some();
    if looked == Some(&work.seq) {
        return Vec::new();
    }
    view.looked.insert(environment.clone(), work.seq);
    // A terminal no longer listed has nothing to show; its pane is closed.
    let mut effects = vec![Effect::KeepPanes {
        environment: environment.clone(),
        terminals: now.terminals.iter().map(|s| s.id).collect(),
    }];
    // Told only of what changed since the window first read the work, and
    // only when the settings ask for it.
    let proposed = crate::overlay::proposed_anew(state, environment);
    if seen && state.config.settings.notify_waiting && !proposed.is_empty() {
        effects.push(Effect::NotifyWaiting(proposed));
    }
    state.content.restored = true;
    effects
}

/// The content as the window last closed comes back with what it shows that
/// is listed, now with `environment`'s tabs too, unless it was changed since
/// it came back or something was opened before it could.
fn restore_listed(state: &mut ViewState, environment: &EnvironmentId) {
    let view = &mut state.content;
    let Some(mut restore) = view.restore.take() else {
        return;
    };
    if !restore.listed.insert(environment.clone()) {
        view.restore = Some(restore);
        return;
    }
    if !restore.unchanged(&view.windows) {
        return;
    }
    let own = &state.hosts.environment;
    let hosts = &state.hosts;
    let driven = &state.driven;
    let listed = &restore.listed;
    let was = view.active().cloned();
    view.windows = Content::from_kept(restore.kept.clone(), |name| {
        let tab = from_kept(&name, own).filter(|tab| listed.contains(tab.environment()))?;
        let listing = hosts
            .work(tab.environment())
            .and_then(|w| w.tree.listed.as_deref());
        match listing.and_then(|l| successor(l, &tab)) {
            Some(next) => Some(next),
            None => (listed_at(hosts, driven, &tab).is_some()
                || listing.is_some_and(|l| waits(l, &tab)))
            .then_some(tab),
        }
    });
    restore.made = Some(view.windows.clone());
    let done = restore.environments(own).is_subset(&restore.listed);
    let now = view.active().cloned();
    if now != was
        && let Some(tab) = now
    {
        view.place = listed_at(hosts, driven, &tab);
    }
    if !done {
        view.restore = Some(restore);
    }
}
