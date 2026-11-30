//! What the window's tests start from: the host's first listing, the sessions
//! a server drives as the window's tests name them, and the messages that
//! show a tab.
//!
//! The work itself is built with `adroit_model::testing` and
//! `adroit_protocol::testing`; this adds only what the window's tests share
//! on top.

use adroit_model::EnvironmentId;
pub use adroit_model::testing::{shell, worktree};
pub use adroit_protocol::testing::{
    ListedBuilder, PatchBuilder, REPO, SnapshotBuilder, listed, patch, snapshot,
};

use crate::content::Tab;
use crate::msg::Msg;
use crate::tree::Place;

/// The host's first word, listing no shells.
pub fn listing() -> SnapshotBuilder {
    snapshot().listed(listed())
}

/// The host's first word, listing no shells and, as the host keeps the
/// workspaces the sessions it drives work in, `dirs`, each the main
/// checkout of a repository of its own.
pub fn listing_in(dirs: &[&str]) -> SnapshotBuilder {
    let listed = dirs.iter().fold(listed(), |listed, dir| {
        listed
            .found(*dir, Some(worktree(*dir, *dir, "main")))
            .kept(*dir)
    });
    snapshot().listed(listed)
}

/// Show `thing` in the focused window, wherever the tree stands.
pub fn show(thing: Tab) -> Msg {
    Msg::Show {
        thing,
        place: None,
        how: None,
    }
}

/// Show `thing` with the tree's cursor at the worktree `worktree`.
pub fn show_in(thing: Tab, worktree: &str) -> Msg {
    Msg::Show {
        thing,
        place: Some(Place::at(&here(), worktree)),
        how: None,
    }
}

/// The environment a test's window is in: that of a window opened without
/// one.
pub fn here() -> EnvironmentId {
    EnvironmentId::unbound()
}

/// The tab of the session `id` the server of the test's own environment
/// drives.
pub fn session_tab(id: &str) -> Tab {
    Tab::Driven(here(), id.into())
}

/// An environment a test's window shows beside its own.
pub fn there() -> EnvironmentId {
    EnvironmentId::new("there")
}

/// The window shows `there()` too, called "There", whose host lists the
/// worktrees at `dirs` as [`listing_in`] does.
pub fn shows_there(run: crate::scenario::Scenario, dirs: &[&str]) -> crate::scenario::Scenario {
    run.send(Msg::EnvironmentOpened {
        environment: there(),
        name: "There".into(),
    })
    .event_from(there(), listing_in(dirs))
}

/// A session the server drives, running in a worktree of its own under
/// [`REPO`], named unlike its id so a test sees which of the two the window
/// shows.
pub fn driven(id: &str) -> DrivenBuilder {
    DrivenBuilder(adroit_protocol::SessionSummary {
        id: id.into(),
        agent: "claude".into(),
        dir: format!("{REPO}/{id}"),
        name: Some(format!("{id}-name")),
        running: true,
        ..Default::default()
    })
}

/// A session the server drives, as a test makes it.
#[derive(Debug, Clone)]
pub struct DrivenBuilder(adroit_protocol::SessionSummary);

impl DrivenBuilder {
    pub fn dir(mut self, dir: impl Into<String>) -> Self {
        self.0.dir = dir.into();
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.0.name = Some(name.into());
        self
    }

    pub fn agent(mut self, agent: impl Into<String>) -> Self {
        self.0.agent = agent.into();
        self
    }

    pub fn profile(mut self, profile: impl Into<String>) -> Self {
        self.0.profile = Some(profile.into());
        self
    }

    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.0.code = Some(code.into());
        self
    }

    pub fn conversation(mut self, conversation: impl Into<String>) -> Self {
        self.0.conversation = Some(conversation.into());
        self
    }

    /// Started by the session with the code `code`.
    pub fn parent(mut self, code: impl Into<String>) -> Self {
        self.0.parent = Some(code.into());
        self
    }

    /// A turn of it is in flight.
    pub fn working(mut self) -> Self {
        self.0.working = true;
        self
    }

    /// An ask of it waits on the user.
    pub fn waiting(mut self) -> Self {
        self.0.waiting = true;
        self
    }

    /// Its driver ended.
    pub fn ended(mut self) -> Self {
        self.0.running = false;
        self
    }

    pub fn build(self) -> adroit_protocol::SessionSummary {
        self.0
    }
}

impl From<DrivenBuilder> for adroit_protocol::SessionSummary {
    fn from(builder: DrivenBuilder) -> Self {
        builder.0
    }
}

/// The server of `environment` lists the sessions it drives as `sessions`.
pub fn drives_in<S: Into<adroit_protocol::SessionSummary>>(
    environment: EnvironmentId,
    sessions: impl IntoIterator<Item = S>,
) -> Msg {
    Msg::Sessions {
        environment,
        reply: adroit_protocol::SessionsReply::Listed {
            sessions: sessions.into_iter().map(Into::into).collect(),
        },
    }
}

/// The server of the test's own environment lists the sessions it drives as
/// `sessions`.
pub fn drives<S: Into<adroit_protocol::SessionSummary>>(
    sessions: impl IntoIterator<Item = S>,
) -> Msg {
    drives_in(here(), sessions)
}

/// The window shows `there()` too, called "There", whose host lists nothing
/// and whose server drives `sessions`.
pub fn drives_there<S: Into<adroit_protocol::SessionSummary>>(
    run: crate::scenario::Scenario,
    sessions: impl IntoIterator<Item = S>,
) -> crate::scenario::Scenario {
    run.send(Msg::EnvironmentOpened {
        environment: there(),
        name: "There".into(),
    })
    .event_from(there(), listing())
    .send(drives_in(there(), sessions))
}
