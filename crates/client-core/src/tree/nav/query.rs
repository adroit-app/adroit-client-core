//! Plain questions about the tree: where a session is, whether it is still
//! listed, the tree narrowed to a name, where a row works.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use adroit_model::Tree;

use super::Item;
use crate::picker::fuzzy::Query;
use crate::tree::Place;

/// Whether `name` is kept by the filter `text`, as [`narrowed`] keeps a
/// session.
pub fn shown_by(text: &str, name: &str) -> bool {
    let query = Query::new(text);
    query.is_empty() || query.matches(name)
}

/// `tree` with only the terminals whose names match `text` as the pickers
/// match, and the worktrees and workspaces that still hold one or are among
/// `kept`, those where a session the filter keeps works; a workspace or a
/// worktree whose own name matches keeps everything beneath it. A `text`
/// that asks nothing keeps everything.
pub fn narrowed(tree: &Tree, text: &str, kept: &HashSet<PathBuf>) -> Tree {
    let query = Query::new(text);
    if query.is_empty() {
        return tree.clone();
    }
    let named = |name: &str| query.matches(name);
    let mut out = tree.clone();
    for ws in &mut out.workspaces {
        if named(&ws.name) {
            continue;
        }
        ws.worktrees.retain_mut(|w| {
            let own = w.worktree.branch.as_deref().is_some_and(named)
                || w.worktree
                    .path
                    .file_name()
                    .is_some_and(|f| named(&f.to_string_lossy()));
            if !own {
                w.terminals.retain(|s| named(&s.name));
            }
            own || !w.terminals.is_empty() || kept.contains(&w.worktree.path)
        });
    }
    out.workspaces
        .retain(|ws| named(&ws.name) || !ws.worktrees.is_empty());
    out
}

/// The worktree or directory an item works in: a session's own, the one a
/// shell was started in, a worktree itself, a workspace's main checkout or
/// directory.
pub fn place_of(tree: &Tree, item: &Item) -> Option<Place> {
    let at = |worktree: &Path| Place::at(item.environment(), worktree);
    match item {
        Item::Terminal(_, id) => tree.terminal(*id).map(|(_, _, s)| at(&s.cwd)),
        Item::Worktree(_, path)
        | Item::Heading(_, path, _)
        | Item::Driven(_, path, _)
        | Item::File { worktree: path, .. } => Some(at(path)),
        Item::Gathered(own) => place_of(tree, own),
        Item::Environment(_) | Item::Waiting(..) => None,
        // Not the root itself: a bare repository, a submodule or a separate
        // git directory is named by its git directory.
        Item::Workspace(_, root)
        | Item::Across(_, root, _)
        | Item::GitHub(_, root, _)
        | Item::GitHubItem(_, root, ..)
        | Item::GitHubFailed(_, root, _) => {
            let ws = tree.workspaces.iter().find(|ws| &ws.root == root)?;
            if ws.scratch {
                return Some(at(root));
            }
            let main = ws.worktrees.iter().find(|w| w.worktree.is_main());
            main.or(ws.worktrees.first()).map(|w| at(&w.worktree.path))
        }
    }
}
