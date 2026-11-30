//! Going from one row, waiting session, session or workspace to the next.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use adroit_model::{EnvironmentId, Tree};

use super::Item;
use crate::content::Tab;
use crate::cursor;
use crate::driven::Driven;
use crate::tree::Place;

/// The item `delta` steps from `current`, clamped to the ends. With nothing
/// selected the first item is chosen.
pub fn step(items: &[Item], current: Option<&Item>, delta: isize) -> Option<Item> {
    if items.is_empty() {
        return None;
    }
    let at = current.and_then(|c| items.iter().position(|i| i == c));
    let next = at.map_or(0, |i| cursor::clamp(i, delta, items.len()));
    Some(items[next].clone())
}

/// The next (or previous) waiting session after `current`, wrapping around,
/// each by its environment and its id there.
pub fn next_waiting(
    inbox: &[(EnvironmentId, String)],
    current: Option<(&EnvironmentId, &str)>,
    forward: bool,
) -> Option<(EnvironmentId, String)> {
    if inbox.is_empty() {
        return None;
    }
    let n = inbox.len();
    let at = current
        .and_then(|(environment, id)| inbox.iter().position(|(e, i)| e == environment && i == id));
    let i = match (at, forward) {
        (Some(i), _) => cursor::wrap(i, if forward { 1 } else { -1 }, n),
        (None, true) => 0,
        (None, false) => n - 1,
    };
    Some(inbox[i].clone())
}

/// `sessions` in the sidebar's order: those of each worktree of `tree` in
/// turn, each by the worktree it works in, then those in no worktree.
fn placed<'a>(tree: &Tree, sessions: &[&'a Driven]) -> Vec<(usize, &'a Driven)> {
    let worktrees: Vec<PathBuf> = tree.worktrees().map(|w| w.worktree.path.clone()).collect();
    let mut all: Vec<(usize, &Driven)> = sessions
        .iter()
        .map(|d| {
            let at = adroit_model::innermost(worktrees.iter(), Path::new(&d.summary.dir))
                .and_then(|w| worktrees.iter().position(|p| p == w))
                .unwrap_or(worktrees.len());
            (at, *d)
        })
        .collect();
    all.sort_by_key(|(at, _)| *at);
    all
}

/// The session after (or before) the one `shown`, over every one of
/// `sessions` in the sidebar's order, folded away or not, wrapping around. A
/// tab that shows no session stands after the sessions of its worktree,
/// `place`; with nothing shown, the first session is next and the last one
/// before.
pub fn next_session(
    tree: &Tree,
    sessions: &[&Driven],
    shown: Option<&Tab>,
    place: Option<&Place>,
    forward: bool,
) -> Option<String> {
    let all = placed(tree, sessions);
    if all.is_empty() {
        return None;
    }
    let n = all.len();
    let at = match shown {
        Some(Tab::Driven(_, id)) => all.iter().position(|(_, d)| &d.summary.id == id),
        _ => None,
    };
    let i = match at {
        Some(i) => cursor::wrap(i, if forward { 1 } else { -1 }, n),
        None => {
            let worktree =
                place.and_then(|p| tree.worktrees().position(|w| w.worktree.path == p.worktree));
            let after = worktree.map_or(0, |wt| all.iter().filter(|(w, _)| *w <= wt).count());
            cursor::wrap(after, if forward { 0 } else { -1 }, n)
        }
    };
    Some(all[i].1.summary.id.clone())
}

/// A session of the workspace after (or before) the one shown, in the
/// tree's order, passing over workspaces where none of `sessions` works and
/// wrapping around: the session `last` shown there, by the workspace's root,
/// or else its first. A tab that shows no session goes from the workspace of
/// its worktree, `place`; with neither, the first workspace is next and the
/// last one before.
pub fn next_workspace(
    tree: &Tree,
    sessions: &[&Driven],
    shown: Option<&Tab>,
    place: Option<&Place>,
    last: &HashMap<PathBuf, String>,
    forward: bool,
) -> Option<String> {
    let all = &tree.workspaces;
    let n = all.len();
    let worktrees: Vec<PathBuf> = tree.worktrees().map(|w| w.worktree.path.clone()).collect();
    let root_of = |d: &Driven| {
        adroit_model::innermost(worktrees.iter(), Path::new(&d.summary.dir))
            .and_then(|w| tree.workspace_of(w))
            .map(|ws| ws.root.clone())
    };
    let ordered = placed(tree, sessions);
    let of = |root: &Path| -> Vec<&Driven> {
        ordered
            .iter()
            .map(|(_, d)| *d)
            .filter(|d| root_of(d).as_deref() == Some(root))
            .collect()
    };
    let session = match shown {
        Some(Tab::Driven(_, id)) => sessions
            .iter()
            .find(|d| &d.summary.id == id)
            .and_then(|d| root_of(d)),
        _ => None,
    };
    let at = session
        .and_then(|root| all.iter().position(|ws| ws.root == root))
        .or_else(|| {
            let p = place?;
            all.iter()
                .position(|ws| ws.worktrees.iter().any(|w| w.worktree.path == p.worktree))
        });
    let order: Vec<usize> = match (at, forward) {
        (Some(i), true) => (1..=n).map(|d| (i + d) % n).collect(),
        (Some(i), false) => (1..=n).map(|d| (i + n - d) % n).collect(),
        (None, true) => (0..n).collect(),
        (None, false) => (0..n).rev().collect(),
    };
    let (ws, there) = order
        .into_iter()
        .map(|i| &all[i])
        .map(|ws| (ws, of(&ws.root)))
        .find(|(_, there)| !there.is_empty())?;
    let remembered = last
        .get(&ws.root)
        .filter(|id| there.iter().any(|d| &d.summary.id == *id));
    remembered
        .cloned()
        .or_else(|| there.first().map(|d| d.summary.id.clone()))
}
