//! The sessions a server drives nested under the sessions that started them,
//! as the tree lists them.

use std::collections::{HashMap, HashSet};

use adroit_model::SessionCode;

use crate::driven::Driven;

/// The ids of `sessions` a filter keeps: those `matches` says it answers to,
/// with the sessions that started them and those they started, so a session
/// is shown with the rest of its family.
pub fn kept_by(sessions: &[&Driven], matches: impl Fn(&Driven) -> bool) -> HashSet<String> {
    let matched: Vec<&Driven> = sessions.iter().copied().filter(|d| matches(d)).collect();
    let by_code: HashMap<SessionCode, &Driven> = sessions
        .iter()
        .filter_map(|d| Some((d.code()?, *d)))
        .collect();
    let mut kept = HashSet::new();
    for d in &matched {
        let mut up = d.parent();
        let mut seen = HashSet::new();
        while let Some(code) = up.filter(|c| seen.insert(c.clone())) {
            let Some(parent) = by_code.get(&code) else {
                break;
            };
            kept.insert(parent.summary.id.clone());
            up = parent.parent();
        }
    }
    let mut down: Vec<&Driven> = matched.clone();
    while let Some(d) = down.pop() {
        if !kept.insert(d.summary.id.clone()) {
            continue;
        }
        let Some(code) = d.code() else {
            continue;
        };
        down.extend(
            sessions
                .iter()
                .copied()
                .filter(|c| c.parent().as_ref() == Some(&code)),
        );
    }
    kept
}

/// `sessions`, listed together, each session's children right after it in
/// the order given, and each with how many of its ancestors are listed above
/// it. A session whose parent is not among them is listed as one with none;
/// the children of a session `folded` says is folded are left out.
pub fn nested<'a>(
    sessions: &[&'a Driven],
    folded: impl Fn(&Driven) -> bool,
) -> Vec<(&'a Driven, usize)> {
    let codes: HashSet<SessionCode> = sessions.iter().filter_map(|d| d.code()).collect();
    let mut out = Vec::new();
    let mut placed = HashSet::new();
    let mut stack: Vec<(&Driven, usize)> = sessions
        .iter()
        .rev()
        .copied()
        .filter(|d| d.parent().is_none_or(|p| !codes.contains(&p)))
        .map(|d| (d, 0))
        .collect();
    // A family whose codes run in a circle has no root: its first member
    // stands for one, so none of it is lost.
    let mut rest = sessions.iter().copied();
    loop {
        while let Some((d, level)) = stack.pop() {
            if !placed.insert(d.summary.id.clone()) {
                continue;
            }
            out.push((d, level));
            if folded(d) {
                continue;
            }
            let Some(code) = d.code() else {
                continue;
            };
            stack.extend(
                sessions
                    .iter()
                    .rev()
                    .copied()
                    .filter(|c| c.parent().as_ref() == Some(&code))
                    .map(|c| (c, level + 1)),
            );
        }
        match rest.find(|d| !placed.contains(&d.summary.id)) {
            Some(d) if !hidden_under_folded(d, sessions, &out, &folded) => stack.push((d, 0)),
            Some(_) => {}
            None => break,
        }
    }
    out
}

/// Whether `d` is left out as a descendant of a session listed and folded.
fn hidden_under_folded(
    d: &Driven,
    sessions: &[&Driven],
    out: &[(&Driven, usize)],
    folded: &impl Fn(&Driven) -> bool,
) -> bool {
    let mut up = d.parent();
    let mut seen = HashSet::new();
    while let Some(code) = up.filter(|c| seen.insert(c.clone())) {
        if out
            .iter()
            .any(|(o, _)| o.code().as_ref() == Some(&code) && folded(o))
        {
            return true;
        }
        up = sessions
            .iter()
            .find(|s| s.code().as_ref() == Some(&code))
            .and_then(|s| s.parent());
    }
    false
}

/// Whether any of `sessions` was started by `d`.
pub fn starts_any(d: &Driven, sessions: &[&Driven]) -> bool {
    d.code()
        .is_some_and(|code| sessions.iter().any(|s| s.parent().as_ref() == Some(&code)))
}
