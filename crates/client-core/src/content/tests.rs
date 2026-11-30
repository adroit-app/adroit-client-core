use crate::testing::here;
use std::collections::BTreeSet;

use adroit_model::TerminalProgram;
use adroit_protocol::Request;

use super::*;

const CHANGES: usize = 1;
use crate::actions::Action;
use crate::chrome::panels::layout::Side;
use crate::msg::Msg;
use crate::scenario::Scenario;
use crate::testing::{
    DrivenBuilder, driven, drives, drives_there, listed, patch, session_tab, shell, show, show_in,
    snapshot, there,
};
use crate::tree::nav::Item;

fn place(worktree: &str) -> Option<Place> {
    Some(Place::at(&here(), worktree))
}

fn active(run: &Scenario) -> Option<Tab> {
    run.state().content.active().cloned()
}

fn shown(run: &Scenario) -> Vec<Tab> {
    run.state()
        .content
        .windows
        .shown()
        .into_iter()
        .cloned()
        .collect()
}

/// The window opened, having kept the content showing `kept` alone.
fn opened(kept: Option<Tab>) -> Msg {
    let mut windows = Content::default();
    if let Some(tab) = kept {
        windows.open(tab);
    }
    opened_with(&windows)
}

fn opened_with(windows: &Content<Tab>) -> Msg {
    Msg::ContentOpened {
        kept: windows.kept(kept_name),
        scratch: "/scratch".into(),
    }
}

/// The window as it stands once the first listing came: what it kept
/// had its chance to come back.
fn listed_with(sessions: impl IntoIterator<Item = DrivenBuilder>) -> Scenario {
    Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed()))
        .send(drives(sessions))
}

#[test]
fn the_panes_kept_are_those_of_what_a_new_listing_lists() {
    let run = Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed().terminal(shell(7, "/r"))));
    let kept = run
        .last_effects()
        .iter()
        .filter(|e| matches!(e, Effect::KeepPanes { .. }))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        kept,
        [Effect::KeepPanes {
            environment: here(),
            terminals: BTreeSet::from([7]),
        }]
    );
    // A pane started since the listing stays until the host lists anew.
    let told = run.send(show(Tab::Terminal(here(), 8)));
    assert!(
        !told
            .last_effects()
            .iter()
            .any(|e| matches!(e, Effect::KeepPanes { .. }))
    );
}

#[test]
fn the_tab_kept_from_the_last_run_comes_back_once_listed() {
    let a = Tab::Terminal(here(), 1);
    // (opened before the listing, what shows after it)
    let cases = [
        (None, Some(a.clone())),
        (
            Some(Tab::Terminal(here(), 2)),
            Some(Tab::Terminal(here(), 2)),
        ),
    ];
    for (before, after) in cases {
        let run = Scenario::new()
            .send(opened(Some(a.clone())))
            .send_all(before.clone().map(show))
            .event(
                snapshot().listed(
                    listed()
                        .terminal(shell(1, "/r/a"))
                        .terminal(shell(2, "/r/b")),
                ),
            );
        assert_eq!(active(&run), after, "{before:?}");
        if before.is_none() {
            assert_eq!(run.state().content.place, place("/r/a"));
        }
    }
}

#[test]
fn a_content_kept_before_environments_comes_back_in_the_window_s_environment() {
    let here = EnvironmentId::new("here");
    let earlier = r#"{"tabs":[{"root":{"window":"terminal:7"},"focus":0}],"current":0}"#;
    let run = Scenario::new()
        .send(Msg::Opened {
            home: "/home".into(),
            environment: here.clone(),
        })
        .send(Msg::ContentOpened {
            kept: read_kept(earlier),
            scratch: "/scratch".into(),
        })
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))));
    assert_eq!(active(&run), Some(Tab::Terminal(here, 7)));
}

#[test]
fn a_kept_tab_comes_back_when_the_terminals_were_listed_before_the_window_opened() {
    let tab = Tab::Terminal(here(), 7);
    let run = Scenario::new()
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))))
        .send(opened(Some(tab.clone())));
    assert_eq!(active(&run), Some(tab));
}

#[test]
fn the_prompt_shows_what_is_written_for_a_kept_tab_that_comes_back() {
    let run = Scenario::new()
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))))
        .send(opened(Some(Tab::Terminal(here(), 7))));
    let told: Vec<&Option<Tab>> = run
        .effects()
        .iter()
        .filter_map(|e| match e {
            Effect::PromptShow(tab) => Some(tab),
            _ => None,
        })
        .collect();
    assert_eq!(told, [&Some(Tab::Terminal(here(), 7))]);
}

#[test]
fn a_kept_tab_not_listed_at_first_is_given_up() {
    let run = Scenario::new()
        .send(opened(Some(Tab::Terminal(here(), 7))))
        .event(snapshot().listed(listed()))
        .event(patch(2).listed(listed().terminal(shell(7, "/r"))));
    assert_eq!(active(&run), None);
}

fn kept_content(run: &Scenario) -> Vec<Kept<String>> {
    run.last_effects()
        .iter()
        .filter_map(|e| match e {
            Effect::KeepContent(k) => Some(k.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_content_is_kept_for_the_next_run_as_it_changes_once_the_kept_content_had_its_chance() {
    let shows = |run: &Scenario| vec![run.state().content.windows.kept(kept_name)];
    let before = Scenario::new()
        .send(opened(None))
        .send(show(session_tab("a")));
    assert!(
        !before
            .effects()
            .iter()
            .any(|e| matches!(e, Effect::KeepContent(_)))
    );
    let listed = before.event(snapshot().listed(listed()));
    assert_eq!(kept_content(&listed), shows(&listed));
    let split = listed.send(Msg::Window(Action::WindowVsplit));
    assert_eq!(kept_content(&split), shows(&split));
    assert_eq!(shows(&split)[0].tabs.len(), 1);
    let border = split.state().content.windows.current().unwrap().borders()[0].clone();
    let dragging = split
        .send(Msg::WindowDragStart {
            border,
            from: 500.0,
            px: 1000.0,
        })
        .send(Msg::WindowDragMove(600.0));
    assert!(kept_content(&dragging).is_empty(), "kept once dropped");
    let dropped = dragging.send(Msg::WindowDragEnd);
    assert_eq!(kept_content(&dropped), shows(&dropped));
    let closed = dropped.send(Msg::Window(Action::TabClose));
    assert_eq!(kept_content(&closed), [Kept::default()]);
}

#[test]
fn the_content_kept_from_the_last_run_comes_back_once_listed_without_what_cannot() {
    let gone = Tab::Terminal(here(), 99);
    let mut was = Content::default();
    was.open(Tab::Terminal(here(), 1));
    was.split(Axis::Row, gone.clone());
    was.split(Axis::Column, Tab::Terminal(here(), 7));
    was.open_tab(Tab::Terminal(here(), 2));
    was.open_tab(gone.clone());
    was.go_to_tab(0);
    let run = Scenario::new().send(opened_with(&was)).event(
        snapshot().listed(
            listed()
                .terminal(shell(1, "/r/a"))
                .terminal(shell(2, "/r/b"))
                .terminal(shell(7, "/r/a")),
        ),
    );
    let mut ended = was.clone();
    ended.close_showing(|t| *t == gone);
    let windows = &run.state().content.windows;
    assert_eq!(windows.kept(kept_name), ended.kept(kept_name));
    assert_eq!(windows.tabs().len(), 2);
    assert_eq!(active(&run), Some(Tab::Terminal(here(), 7)));
    assert_eq!(run.state().content.place, place("/r/a"));
}

#[test]
fn a_kept_content_of_which_nothing_can_come_back_opens_empty() {
    let mut was = Content::default();
    was.open(Tab::Terminal(here(), 8));
    was.open_tab(Tab::Terminal(here(), 9));
    let run = Scenario::new()
        .send(opened_with(&was))
        .event(snapshot().listed(listed().terminal(shell(1, "/r"))));
    assert!(run.state().content.windows.is_empty());
}

#[test]
fn the_middle_follows_what_the_focused_window_shows() {
    let run = Scenario::new()
        .send(opened(None))
        .event(
            snapshot().listed(
                listed()
                    .terminal(shell(1, "/r/a"))
                    .terminal(shell(2, "/r/b")),
            ),
        )
        .send(show(Tab::Terminal(here(), 1)));
    assert_eq!(run.state().content.place, place("/r/a"));
    let b = run.send(show(Tab::Terminal(here(), 2)));
    assert_eq!(b.state().content.place, place("/r/b"));
    // A tab whose thing is placed nowhere leaves the middle where it is.
    let nowhere = b.send(show(Tab::Viewer(here(), "/elsewhere/a.png".into())));
    assert_eq!(nowhere.state().content.place, place("/r/b"));
}

#[test]
fn the_session_last_shown_in_a_workspace_is_remembered() {
    let run = Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed().kept("/r")))
        .send(drives([driven("a").dir("/r"), driven("b").dir("/r")]))
        .send(show(session_tab("a")))
        .send(show(session_tab("b")));
    assert_eq!(
        run.state()
            .content
            .last_shown
            .get(std::path::Path::new("/r")),
        Some(&"b".to_string())
    );
}

#[test]
fn a_draft_no_window_shows_is_given_up_with_its_options() {
    let run = Scenario::new().send(Msg::Draft {
        worktree: "/w".into(),
        write: false,
    });
    let draft = active(&run).unwrap();
    assert!(run.state().content.drafts.options.contains_key(&draft));
    let closed = run.send(Msg::Window(Action::TabClose));
    assert!(closed.state().content.drafts.options.is_empty());
}

#[test]
fn a_draft_takes_the_options_chosen_with_nothing_open() {
    let chosen = DraftOptions {
        model: Some("m".into()),
        ..Default::default()
    };
    let run = Scenario::new()
        .send(Msg::DraftOptions {
            tab: None,
            options: chosen.clone(),
        })
        .send(Msg::Draft {
            worktree: "/w".into(),
            write: true,
        });
    let draft = active(&run).unwrap();
    assert_eq!(
        run.state().content.drafts.options.get(&draft),
        Some(&chosen)
    );
    assert_eq!(run.state().content.drafts.next, None);
    assert_eq!(run.state().content.focus, Area::Prompt);
    assert!(run.last_effects().contains(&Effect::StartWriting));
    assert_eq!(run.state().content.place, place("/w"));
}

#[test]
fn closing_the_last_window_of_a_draft_hands_its_prompt_on() {
    // (shown besides the draft, where its prompt goes)
    let cases = [
        (None, None),
        (
            Some(Tab::Driven(here(), "a".into())),
            Some(Tab::Driven(here(), "a".into())),
        ),
        (Some(Tab::Terminal(here(), 1)), None),
    ];
    for (besides, to) in cases {
        let run = Scenario::new()
            .send_all(besides.clone().map(show))
            .send_all(besides.iter().map(|_| Msg::Window(Action::WindowSplit)))
            .send(Msg::Draft {
                worktree: "/w".into(),
                write: false,
            })
            .send(Msg::Window(Action::WindowQuit));
        assert!(
            run.last_effects()
                .contains(&Effect::PromptClose(to.clone())),
            "{besides:?}: {:?}",
            run.last_effects()
        );
    }
}

#[test]
fn hiding_the_panel_with_the_keys_gives_them_to_the_console() {
    // (the keys' area, the panel hidden, where the keys are after)
    let cases = [
        (Area::Sidebar, Side::Sidebar, Area::Console),
        (Area::Details, Side::Details, Area::Console),
        (Area::Sidebar, Side::Details, Area::Sidebar),
        (Area::Prompt, Side::Sidebar, Area::Prompt),
    ];
    for (area, side, after) in cases {
        let run = Scenario::new()
            .send(Msg::Focus(area))
            .send(Msg::PanelToggle(side));
        assert_eq!(run.state().content.focus, after, "{area:?} {side:?}");
    }
}

#[test]
fn a_panel_hidden_from_the_start_leaves_the_keys_where_they_are() {
    let layout = crate::chrome::panels::layout::Layout {
        show_sidebar: false,
        ..Default::default()
    };
    let run = Scenario::new().send(Msg::PanelsKept(layout));
    assert_eq!(run.state().content.focus, Area::Sidebar);
}

#[test]
fn the_focused_window_is_marked_only_while_the_content_has_the_keys() {
    let shown = || Scenario::new().send(show(session_tab("a")));
    let window = shown().state().content.windows.focused_window();
    assert!(window.is_some());
    // (the keys' area, whether the focused window is marked)
    let cases = [
        (Area::Sidebar, false),
        (Area::Details, false),
        (Area::Console, true),
        (Area::Prompt, true),
    ];
    for (area, marked) in cases {
        let at = shown().send(Msg::Focus(area));
        let expected = if marked { window } else { None };
        assert_eq!(at.state().content.marked_window(), expected, "{area:?}");
    }
    // Coming back from the tree marks the window the keys left.
    let back = shown()
        .send(Msg::Focus(Area::Sidebar))
        .send(Msg::Focus(Area::Console));
    assert_eq!(back.state().content.marked_window(), window);
}

#[test]
fn a_shell_shown_takes_the_keys_from_the_prompt() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Prompt))
        .send(show(Tab::Terminal(here(), 1)));
    assert_eq!(run.state().content.focus, Area::Console);
}

#[test]
fn coming_into_the_prompt_shows_the_console_live_again() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Console));
    assert!(!run.last_effects().contains(&Effect::ConsoleLive));
    let into = run.send(Msg::Focus(Area::Prompt));
    assert!(into.last_effects().contains(&Effect::ConsoleLive));
    let again = into.send(Msg::Focus(Area::Prompt));
    assert!(!again.last_effects().contains(&Effect::ConsoleLive));
}

#[test]
fn the_window_back_key_returns_to_where_the_keys_were() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Console))
        .send(Msg::Focus(Area::Details))
        .send(Msg::Window(Action::WindowBack));
    assert_eq!(run.state().content.focus, Area::Console);
}

#[test]
fn the_window_keys_leave_a_hidden_panel_alone() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Console))
        .send(Msg::PanelToggle(Side::Sidebar))
        .send(Msg::Window(Action::WindowLeft));
    assert_eq!(run.state().content.focus, Area::Console);
}

#[test]
fn the_window_keys_split_close_and_go_through_tabs() {
    let a = Tab::Driven(here(), "a".into());
    let split = || {
        Scenario::new()
            .send(show(a.clone()))
            .send(Msg::Window(Action::WindowVsplit))
    };
    let two = split();
    assert_eq!(
        two.state()
            .content
            .windows
            .current()
            .unwrap()
            .windows()
            .len(),
        2
    );
    let one = split().send(Msg::Window(Action::WindowOnly));
    assert_eq!(
        one.state()
            .content
            .windows
            .current()
            .unwrap()
            .windows()
            .len(),
        1
    );
    let tabs = two
        .send(Msg::Window(Action::WindowToTab))
        .send(Msg::Window(Action::TabGo(1)));
    assert_eq!(tabs.state().content.windows.current_index(), 0);
    let next = tabs.send(Msg::Window(Action::TabNext));
    assert_eq!(next.state().content.windows.current_index(), 1);
}

#[test]
fn the_tab_keys_step_the_details_sheets_while_the_details_have_the_keys() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Details))
        .send(Msg::Window(Action::TabNext));
    assert_eq!(run.state().details.drill.tab(), CHANGES);
}

#[test]
fn a_new_window_splits_off_a_draft_in_the_middle_s_worktree() {
    // (the middle, where the draft runs)
    let cases = [(place("/w"), "/w"), (None, "/scratch")];
    for (middle, at) in cases {
        let run = Scenario::new()
            .send(opened(None))
            .send(Msg::Show {
                thing: Tab::Terminal(here(), 1),
                place: middle.clone(),
                how: None,
            })
            .send(Msg::Window(Action::WindowNew));
        let draft = active(&run);
        assert!(
            matches!(&draft, Some(Tab::Draft { worktree, .. }) if worktree == std::path::Path::new(at)),
            "{middle:?}: {draft:?}"
        );
        assert_eq!(run.state().content.windows.shown().len(), 2);
        assert_eq!(run.state().content.focus, Area::Prompt);
    }
}

#[test]
fn a_new_session_or_shell_starts_in_the_selected_row_s_worktree_from_the_tree() {
    let base = || {
        listed_with([driven("a"), driven("b")])
            .send(show_in(session_tab("a"), "/r/a"))
            .send(Msg::TreeSelect(Some(Item::Driven(
                here(),
                "/r/b".into(),
                "b".into(),
            ))))
    };
    // (where the keys are, the worktree)
    let cases = [(Area::Sidebar, "/r/b"), (Area::Console, "/r/a")];
    for (area, at) in cases {
        let shell = base()
            .send(Msg::Focus(area))
            .send(Msg::Window(Action::ShellOpen));
        assert_eq!(
            shell.last_effects(),
            [Effect::StartTerminal(TerminalAsk {
                place: place(at).unwrap(),
                runs: TerminalProgram::Shell,
                file: None,
                opening: Opening::Existing,
                focus: true,
            })],
            "{area:?}"
        );
        let new = base()
            .send(Msg::Focus(area))
            .send(Msg::Window(Action::SessionNew));
        assert!(
            matches!(active(&new), Some(Tab::Draft { worktree, .. }) if worktree == std::path::Path::new(at)),
            "{area:?}"
        );
    }
}

#[test]
fn opening_a_row_shows_what_it_stands_for_and_may_take_the_keys() {
    let row = Item::Driven(here(), "/r".into(), "a".into());
    let run = listed_with([driven("a").dir("/r")]).send(Msg::OpenRow {
        item: row.clone(),
        how: Some(Opening::Existing),
        take_keys: false,
    });
    assert_eq!(active(&run), Some(session_tab("a")));
    assert_eq!(run.state().content.focus, Area::Sidebar);
    assert_eq!(run.state().tree.selected, Some(row.clone()));
    let keys = listed_with([driven("a").dir("/r")]).send(Msg::OpenRow {
        item: row,
        how: Some(Opening::Existing),
        take_keys: true,
    });
    assert_eq!(keys.state().content.focus, Area::Console);
}

#[test]
fn a_row_clicked_opens_as_cursor_go_opens_it() {
    let item = Item::Driven(here(), "/r".into(), "a".into());
    let clicked = listed_with([driven("a").dir("/r")]).send(Msg::RowClicked(item.clone()));
    let gone = listed_with([driven("a").dir("/r")]).send(Msg::OpenRow {
        item,
        how: Some(Opening::Existing),
        take_keys: true,
    });
    assert_eq!(active(&clicked), active(&gone));
    assert_eq!(clicked.state().content.focus, Area::Console);
    assert_eq!(clicked.last_effects(), gone.last_effects());
}

#[test]
fn a_worktree_s_row_clicked_folds_and_unfolds_it_and_opens_nothing() {
    let run = with_a_worktree();
    let row = first_worktree(&run);
    let unfolded = run.send(Msg::RowClicked(row.clone()));
    assert!(unfolded.state().tree.folds.is_open(&row));
    let folded = unfolded.send(Msg::RowClicked(row.clone()));
    assert!(!folded.state().tree.folds.is_open(&row));
    assert_eq!(active(&folded), None);
    assert_eq!(folded.state().tree.selected, Some(row));
}

/// The window once its host listed a shell in the worktree `/r`.
fn with_a_worktree() -> Scenario {
    Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed().terminal(shell(1, "/r"))))
}

/// The row of the first worktree the tree lists.
fn first_worktree(run: &Scenario) -> Item {
    Item::Worktree(
        here(),
        crate::tree::listed(run.state().hosts.work(&here()))
            .worktrees()
            .next()
            .unwrap()
            .worktree
            .path
            .clone(),
    )
}

#[test]
fn going_into_an_unfolded_worktree_s_row_opens_a_new_session_s_draft_there() {
    let run = with_a_worktree();
    let row = first_worktree(&run);
    let Item::Worktree(_, path) = &row else {
        unreachable!("a worktree's row")
    };
    let path = path.clone();
    let gone = run
        .send(Msg::TreeFold {
            row: row.clone(),
            open: true,
        })
        .send(Msg::OpenRow {
            item: row,
            how: Some(Opening::Existing),
            take_keys: true,
        });
    assert!(
        matches!(active(&gone), Some(Tab::Draft { worktree, .. }) if worktree == path),
        "{:?}",
        active(&gone)
    );
}

#[test]
fn opening_a_file_s_row_shows_it_in_the_editor_with_the_keys() {
    let file = Item::File {
        environment: here(),
        worktree: "/r".into(),
        path: "/r/a.rs".into(),
        dir: false,
    };
    let run = with_a_worktree().send(Msg::OpenRow {
        item: file,
        how: Some(Opening::Tab),
        take_keys: true,
    });
    assert_eq!(active(&run), Some(Tab::Editor(here(), "/r/a.rs".into())));
    assert_eq!(run.state().content.focus, Area::Console);
}

#[test]
fn a_session_is_shown_wherever_it_works_and_its_row_selected() {
    let run = listed_with([driven("a"), driven("b")])
        .send(show(session_tab("a")))
        .send(Msg::ShowSession(here(), "b".into()));
    assert_eq!(active(&run), Some(session_tab("b")));
    assert_eq!(run.state().content.place, place("/r/b"));
    assert_eq!(
        run.state().tree.selected,
        Some(Item::Driven(here(), "/r/b".into(), "b".into()))
    );
    let unlisted = run.send(Msg::ShowSession(here(), "gone".into()));
    assert_eq!(active(&unlisted), Some(session_tab("b")));
}

#[test]
fn a_closed_shell_gives_its_windows_up_to_another_thing_of_its_worktree() {
    let run = Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed().terminal(shell(1, "/r")).terminal(shell(2, "/r"))))
        .send(Msg::Show {
            thing: Tab::Terminal(here(), 1),
            place: place("/r"),
            how: None,
        })
        .send(Msg::ShellClosed {
            environment: here(),
            id: 1,
        });
    assert_eq!(active(&run), Some(Tab::Terminal(here(), 2)));
    assert!(run.last_effects().contains(&Effect::Host {
        environment: here(),
        request: Request::TerminalClosed { id: 1 },
    }));
    assert!(
        run.last_effects()
            .contains(&Effect::PromptClose(Some(Tab::Terminal(here(), 2))))
    );
}

#[test]
fn dragging_a_border_resizes_the_windows_beside_it() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Window(Action::WindowVsplit));
    let border = run.state().content.windows.current().unwrap().borders()[0].clone();
    let dragged = run
        .send(Msg::WindowDragStart {
            border: border.clone(),
            from: 500.0,
            px: 1000.0,
        })
        .send(Msg::WindowDragMove(600.0));
    let moved = dragged.state().content.windows.current().unwrap().borders()[0].at;
    assert!((moved - (border.at + 0.1)).abs() < 1e-9, "{moved}");
    let dropped = dragged.send(Msg::WindowDragEnd);
    assert_eq!(dropped.state().content.drag, None);
}

fn window_showing(run: &Scenario, name: &str) -> WindowId {
    let thing = session_tab(name);
    run.state()
        .content
        .windows
        .tabs()
        .iter()
        .flat_map(|t| t.windows())
        .find(|w| w.shows == thing)
        .map(|w| w.id)
        .unwrap()
}

#[test]
fn a_window_dragged_onto_a_side_of_another_moves_there_once_let_go() {
    let run = Scenario::new()
        .send(opened(None))
        .send(show(session_tab("a")))
        .event(snapshot().listed(listed()))
        .send(Msg::Show {
            thing: Tab::Driven(here(), "b".into()),
            place: place("/r"),
            how: Some(Opening::Tab),
        });
    let (a, b) = (window_showing(&run, "a"), window_showing(&run, "b"));
    let dragging = run
        .send(Msg::WindowMoveStart {
            window: b,
            tab: None,
            x: 10.0,
            y: 10.0,
        })
        .send(Msg::WindowMoveOver {
            x: 300.0,
            y: 10.0,
            over: Some(DropAt::Side(a, Dir::Left)),
        });
    assert_eq!(
        dragging.state().content.windows.tabs().len(),
        2,
        "moved once let go"
    );
    assert!(kept_content(&dragging).is_empty(), "kept once dropped");
    let dropped = dragging.send(Msg::WindowMoveEnd);
    let windows = &dropped.state().content.windows;
    assert_eq!(windows.tabs().len(), 1);
    assert_eq!(windows.focused(), Some(&Tab::Driven(here(), "b".into())));
    assert_eq!(dropped.state().content.moving, None);
    assert_eq!(
        kept_content(&dropped),
        [dropped.state().content.windows.kept(kept_name)]
    );
}

#[test]
fn a_window_dragged_over_a_tab_shows_it_and_let_go_elsewhere_stays() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Show {
            thing: Tab::Driven(here(), "b".into()),
            place: place("/w"),
            how: Some(Opening::Tab),
        });
    let b = window_showing(&run, "b");
    let over_tab = run
        .send(Msg::WindowMoveStart {
            window: b,
            tab: None,
            x: 10.0,
            y: 10.0,
        })
        .send(Msg::WindowMoveOver {
            x: 50.0,
            y: 10.0,
            over: Some(DropAt::Tab(0)),
        });
    assert_eq!(over_tab.state().content.windows.current_index(), 0);
    let away = over_tab
        .send(Msg::WindowMoveOver {
            x: 400.0,
            y: 400.0,
            over: None,
        })
        .send(Msg::WindowMoveEnd);
    assert_eq!(away.state().content.windows.tabs().len(), 2);
}

#[test]
fn a_tab_dragged_over_another_takes_its_place_without_showing_it() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Show {
            thing: Tab::Driven(here(), "b".into()),
            place: place("/w"),
            how: Some(Opening::Tab),
        });
    let b = window_showing(&run, "b");
    let over = run
        .send(Msg::WindowMoveStart {
            window: b,
            tab: Some(1),
            x: 10.0,
            y: 10.0,
        })
        .send(Msg::WindowMoveOver {
            x: 50.0,
            y: 10.0,
            over: Some(DropAt::Tab(0)),
        });
    assert_eq!(over.state().content.windows.current_index(), 1);
    let dropped = over.send(Msg::WindowMoveEnd);
    let windows = &dropped.state().content.windows;
    assert_eq!(windows.tabs().len(), 2);
    assert_eq!(windows.current_index(), 0);
    assert_eq!(windows.focused(), Some(&Tab::Driven(here(), "b".into())));
}

#[test]
fn a_window_pressed_and_let_go_without_moving_stays() {
    let run = Scenario::new()
        .send(show(session_tab("a")))
        .send(Msg::Window(Action::WindowVsplit));
    let id = run.state().content.windows.focused_window().unwrap();
    let a = run.state().content.windows.current().unwrap().windows()[0].id;
    let clicked = run
        .send(Msg::WindowMoveStart {
            window: id,
            tab: None,
            x: 10.0,
            y: 10.0,
        })
        .send(Msg::WindowMoveOver {
            x: 11.0,
            y: 10.0,
            over: Some(DropAt::Side(a, Dir::Left)),
        })
        .send(Msg::WindowMoveEnd);
    assert_eq!(
        clicked.state().content.windows.current().unwrap().windows()[1].id,
        id
    );
}

#[test]
fn the_details_describe_the_focused_window_s_worktree_and_nothing_while_nothing_is_open() {
    let run = Scenario::new().send(Msg::Show {
        thing: Tab::Driven(here(), "s".into()),
        place: place("/w"),
        how: None,
    });
    assert_eq!(run.state().content.described(), place("/w").as_ref());
    let closed = run.send(Msg::Window(Action::TabClose));
    assert_eq!(closed.state().content.described(), None);
}

#[test]
fn the_host_reads_the_worktree_in_the_middle_while_it_is_there() {
    let watched = |run: &Scenario| {
        run.effects()
            .iter()
            .rev()
            .find_map(|e| match e {
                Effect::Host {
                    request: Request::Watch(sight),
                    ..
                } => Some(sight.place.clone()),
                _ => None,
            })
            .flatten()
    };
    let run = Scenario::new().event(snapshot().listed(listed().terminal(shell(1, "/r/a"))));
    assert_eq!(watched(&run), None);
    let run = run.send(show(Tab::Terminal(here(), 1)));
    assert_eq!(
        watched(&run),
        Some(adroit_protocol::HostPath::local("/r/a"))
    );
}

#[test]
fn the_host_is_told_the_terminals_any_window_shows_so_it_can_quit_those_none_shows() {
    let watched = |run: &Scenario| {
        run.effects()
            .iter()
            .rev()
            .find_map(|e| match e {
                Effect::Host {
                    request: Request::Watch(sight),
                    ..
                } => Some(sight.terminals.clone()),
                _ => None,
            })
            .unwrap_or_default()
    };
    let terminal = |id| Msg::Show {
        thing: Tab::Terminal(here(), id),
        place: place("/r"),
        how: Some(Opening::Tab),
    };
    let run = Scenario::new()
        .send(terminal(1))
        .send(terminal(2))
        .send(show(session_tab("a")));
    assert_eq!(watched(&run), BTreeSet::from([1, 2]));
    let closed = run
        .send(Msg::Window(Action::TabPrev))
        .send(Msg::Window(Action::TabClose));
    assert_eq!(watched(&closed), BTreeSet::from([1]));
}

#[test]
fn a_prompt_goes_to_the_session_s_agent_or_that_of_the_profile_chosen_for_a_draft() {
    use adroit_model::Agent;
    let draft = |dir: &str| Tab::Draft {
        environment: here(),
        worktree: dir.into(),
        id: Default::default(),
    };
    let run = Scenario::new()
        .event(crate::config::testing::configured(
            "profile = \"review\"\n[[profiles]]\nid = \"review\"\nagent = \"codex\"\n[[profiles]]\nid = \"work\"\nagent = \"claude\"\n",
        ))
        .send(opened(None))
        .send(drives([driven("c").dir("/r").agent("codex")]));
    let state = run.state();
    assert_eq!(agent_of(state, Some(&session_tab("c"))), Agent::Codex);
    assert_eq!(agent_of(state, Some(&draft("/r"))), Agent::Codex);
    assert_eq!(agent_of(state, None), Agent::Codex);
    let run = run.send(Msg::DraftProfile {
        tab: Some(draft("/r")),
        profile: "work".parse().unwrap(),
    });
    let state = run.state();
    assert_eq!(agent_of(state, Some(&draft("/r"))), Agent::Claude);
    assert_eq!(agent_of(state, Some(&draft("/other"))), Agent::Claude);
    assert_eq!(agent_of(state, None), Agent::Claude);
    assert_eq!(agent_of(state, Some(&session_tab("c"))), Agent::Codex);
}

#[test]
fn a_file_asked_to_be_edited_starts_a_neovim_on_it_in_its_folder() {
    let run =
        listed_with([driven("a")]).send(Msg::EditFile(here(), "/c/prompt/nvim/init.lua".into()));
    assert_eq!(
        run.last_effects(),
        [Effect::StartTerminal(TerminalAsk {
            place: place("/c/prompt/nvim").unwrap(),
            runs: TerminalProgram::Neovim,
            file: Some("/c/prompt/nvim/init.lua".into()),
            opening: Opening::Existing,
            focus: true,
        })]
    );
}

#[test]
fn a_viewer_of_a_work_machine_s_file_is_refused_and_one_of_this_computer_s_opens() {
    let run = drives_there(listed_with([driven("a")]), [driven("b")])
        .send(Msg::OnWorkMachine(there()))
        .send(show(session_tab("a")));
    let refused = run.send(show(Tab::Viewer(there(), "/w/plot.png".into())));
    assert_eq!(active(&refused), Some(session_tab("a")));
    assert_eq!(
        refused.last_effects(),
        [Effect::Notice(
            "Remote file previews are unavailable".into()
        )]
    );
    let here_too = drives_there(listed_with([driven("a")]), [driven("b")])
        .send(show(Tab::Viewer(there(), "/w/plot.png".into())));
    assert_eq!(
        active(&here_too),
        Some(Tab::Viewer(there(), "/w/plot.png".into()))
    );
}

#[test]
fn a_file_a_document_links_to_opens_by_its_kind_in_the_worktree_it_is_in() {
    let run = || document_work().send(show(Tab::Terminal(here(), 1)));
    let picture = run().send(Msg::OpenFile(here(), "/r/a/docs/shot.png".into()));
    assert_eq!(
        active(&picture),
        Some(Tab::Viewer(here(), "/r/a/docs/shot.png".into()))
    );
    assert_eq!(picture.state().content.place, place("/r/a"));
    let source = run().send(Msg::OpenFile(here(), "/r/a/src/main.rs".into()));
    assert_eq!(
        active(&source),
        Some(Tab::Editor(here(), "/r/a/src/main.rs".into()))
    );
    assert_eq!(source.state().content.place, place("/r/a"));
    let elsewhere = run().send(Msg::OpenFile(here(), "/tmp/notes/b.rs".into()));
    assert_eq!(elsewhere.state().content.place, place("/tmp/notes"));
}

#[test]
fn a_file_asked_to_be_edited_in_another_environment_starts_its_neovim_there() {
    let run = drives_there(listed_with([driven("a")]), [driven("b")])
        .send(Msg::EditFile(there(), "/c/prompt/nvim/init.lua".into()));
    assert!(run.last_effects().iter().any(|e| matches!(
        e,
        Effect::StartTerminal(TerminalAsk { place, .. }) if place.environment == there()
    )));
}

#[test]
fn a_file_asked_to_be_edited_shows_the_neovim_already_on_it_with_the_keys() {
    let nvim = adroit_model::TerminalSession {
        program: TerminalProgram::Neovim,
        file: Some("/c/prompt/nvim/init.lua".into()),
        ..shell(4, "/c/prompt/nvim")
    };
    let run = Scenario::new()
        .event(snapshot().listed(listed().terminal(nvim)))
        .send(Msg::EditFile(here(), "/c/prompt/nvim/init.lua".into()));
    assert_eq!(active(&run), Some(Tab::Terminal(here(), 4)));
    assert_eq!(run.state().content.focus, Area::Console);
    assert!(
        !run.last_effects()
            .iter()
            .any(|e| matches!(e, Effect::StartTerminal(_)))
    );
}

#[test]
fn a_new_session_or_shell_from_another_environment_s_row_starts_in_that_environment() {
    let base = || {
        drives_there(listed_with([driven("a")]), [driven("b")])
            .send(show(session_tab("a")))
            .send(Msg::TreeSelect(Some(Item::Driven(
                there(),
                "/r/b".into(),
                "b".into(),
            ))))
            .send(Msg::Focus(Area::Sidebar))
    };
    let shell = base().send(Msg::Window(Action::ShellOpen));
    assert_eq!(
        shell.last_effects(),
        [Effect::StartTerminal(TerminalAsk {
            place: Place::at(&there(), "/r/b"),
            runs: TerminalProgram::Shell,
            file: None,
            opening: Opening::Existing,
            focus: true,
        })]
    );
    let new = base().send(Msg::Window(Action::SessionNew));
    assert!(
        matches!(active(&new), Some(Tab::Draft { environment, worktree, .. })
            if environment == there() && worktree == std::path::Path::new("/r/b")),
        "{:?}",
        active(&new)
    );
}

#[test]
fn a_shell_started_beside_another_environment_s_tab_starts_in_that_environment() {
    let run = drives_there(listed_with([driven("a")]), [driven("b")])
        .send(Msg::ShowSession(there(), "b".into()))
        .send(Msg::Focus(Area::Console))
        .send(Msg::Window(Action::NeovimOpen));
    assert_eq!(
        run.last_effects(),
        [Effect::StartTerminal(TerminalAsk {
            place: Place::at(&there(), "/r/b"),
            runs: TerminalProgram::Neovim,
            file: None,
            opening: Opening::Existing,
            focus: true,
        })]
    );
}

#[test]
fn a_shell_of_another_environment_closing_is_told_to_that_environment_s_host() {
    let run = drives_there(listed_with([driven("a")]), [driven("b")]).send(Msg::ShellClosed {
        environment: there(),
        id: 1,
    });
    assert!(run.last_effects().contains(&Effect::Host {
        environment: there(),
        request: Request::TerminalClosed { id: 1 },
    }));
}

#[test]
fn a_terminal_opened_in_another_environment_is_told_to_that_environment_s_host() {
    let terminal = shell(4, "/r/b");
    let run = drives_there(listed_with([driven("a")]), [driven("b")]).send(Msg::TerminalOpened {
        environment: there(),
        terminal: terminal.clone(),
    });
    assert_eq!(
        run.last_effects(),
        [Effect::Host {
            environment: there(),
            request: Request::TerminalOpened { terminal },
        }]
    );
}

/// A content kept with a tab of the window's own environment and, after it,
/// one of `there()`, the latter's tab current.
fn kept_across_environments() -> Content<Tab> {
    let mut was = Content::default();
    was.open(Tab::Terminal(here(), 1));
    was.open_tab(Tab::Terminal(there(), 2));
    was
}

/// The window shows `there()` too, called "There", whose host lists the
/// shells `ids`.
fn lists_there(run: Scenario, ids: &[u128]) -> Scenario {
    run.send(Msg::EnvironmentOpened {
        environment: there(),
        name: "There".into(),
    })
    .event_from(
        there(),
        snapshot().listed(listed().terminals(ids.iter().map(|id| shell(*id, "/r/b")))),
    )
}

#[test]
fn the_tabs_kept_of_an_environment_shown_beside_the_own_come_back_once_it_is_listed() {
    let was = kept_across_environments();
    let own_listed = listed_with_kept(&was);
    assert_eq!(shown(&own_listed), [Tab::Terminal(here(), 1)]);
    let run = lists_there(own_listed, &[2]);
    assert_eq!(
        run.state().content.windows.kept(kept_name),
        was.kept(kept_name)
    );
    assert_eq!(active(&run), Some(Tab::Terminal(there(), 2)));
}

#[test]
fn a_kept_tab_of_another_environment_does_not_come_back_once_the_content_was_changed() {
    let changed = listed_with_kept(&kept_across_environments()).send(Msg::Window(Action::TabClose));
    let run = lists_there(changed, &[2]);
    assert_eq!(shown(&run), Vec::<Tab>::new());
}

#[test]
fn a_kept_tab_of_another_environment_its_listing_leaves_out_is_given_up() {
    let run = lists_there(listed_with_kept(&kept_across_environments()), &[3]);
    assert_eq!(shown(&run), [Tab::Terminal(here(), 1)]);
}

/// The window opened having kept `was`, once its own environment listed
/// the shell 1.
fn listed_with_kept(was: &Content<Tab>) -> Scenario {
    Scenario::new()
        .send(opened_with(was))
        .event(snapshot().listed(listed().terminal(shell(1, "/r/a"))))
}

#[test]
fn the_panes_kept_of_each_environment_are_those_its_own_listing_lists() {
    let run = lists_there(listed_with([driven("a")]), &[2]);
    let kept: Vec<Effect> = run
        .last_effects()
        .iter()
        .filter(|e| matches!(e, Effect::KeepPanes { .. }))
        .cloned()
        .collect();
    assert_eq!(
        kept,
        [Effect::KeepPanes {
            environment: there(),
            terminals: BTreeSet::from([2]),
        }]
    );
}

#[test]
fn a_login_terminal_asked_from_another_environment_s_draft_opens_in_that_environment() {
    let profile: adroit_model::profile::ProfileId = "claude".parse().unwrap();
    let run = drives_there(listed_with([driven("a")]), [driven("b")]).send(Msg::OpenLogin {
        environment: there(),
        profile: profile.clone(),
    });
    assert_eq!(
        run.last_effects(),
        [Effect::OpenLogin {
            environment: there(),
            profile,
        }]
    );
}

/// What the terminal host took with it, as the work host lists it: the
/// session or the shell the daemon knew as `id`.
fn interrupted(id: &str) -> adroit_model::Interrupted {
    adroit_model::Interrupted {
        id: id.into(),
        name: format!("{id}-name"),
        cwd: "/r".into(),
        started_ms: 1,
        what: adroit_model::InterruptedKind::Session {
            agent: adroit_model::Agent::Claude,
            profile: adroit_model::profile::ProfileId::builtin(adroit_model::Agent::Claude),
            conversation: Some("c1".into()),
        },
    }
}

#[test]
fn a_shell_s_tab_takes_the_shell_opened_again_for_it() {
    let old = adroit_model::daemon::hex(7);
    let mut again = shell(9, "/r");
    again.restored_from = Some(old.clone());
    let run = listed_with([])
        .send(show(Tab::Terminal(here(), 7)))
        .event(patch(2).listed(listed().interrupted(interrupted(&old))))
        .event(patch(3).listed(listed().terminal(again)));
    assert_eq!(shown(&run), [Tab::Terminal(here(), 9)]);
}

#[test]
fn a_kept_tab_of_what_the_terminal_host_took_comes_back_and_takes_what_stands_for_it() {
    let old = adroit_model::daemon::hex(7);
    let again = || {
        let mut again = shell(9, "/r");
        again.restored_from = Some(old.clone());
        again
    };
    let a = Tab::Terminal(here(), 7);
    let waiting = Scenario::new()
        .send(opened(Some(a.clone())))
        .event(snapshot().listed(listed().interrupted(interrupted(&old))));
    assert_eq!(active(&waiting), Some(a.clone()));
    let back = waiting.event(patch(2).listed(listed().terminal(again())));
    assert_eq!(active(&back), Some(Tab::Terminal(here(), 9)));

    let brought_before = Scenario::new()
        .send(opened(Some(a)))
        .event(snapshot().listed(listed().terminal(again())));
    assert_eq!(active(&brought_before), Some(Tab::Terminal(here(), 9)));
}

/// The work of a worktree `/r/a` with a shell.
fn document_work() -> Scenario {
    Scenario::new()
        .send(opened(None))
        .event(snapshot().listed(listed().terminal(shell(1, "/r/a"))))
}

fn readme() -> Tab {
    Tab::Viewer(here(), "/r/a/README.md".into())
}

fn editing(path: &str) -> Tab {
    Tab::Editor(here(), path.into())
}

fn edit() -> Msg {
    Msg::Window(Action::WindowEdit)
}

fn focused_window(run: &Scenario) -> WindowId {
    run.state().content.windows.focused_window().unwrap()
}

#[test]
fn a_document_s_viewer_switches_in_its_window_to_the_editor_on_it_and_back() {
    let run = document_work().send(show(readme()));
    let window = focused_window(&run);
    let editing_it = run.send(edit());
    assert_eq!(active(&editing_it), Some(editing("/r/a/README.md")));
    assert!(
        !editing_it
            .last_effects()
            .iter()
            .any(|e| matches!(e, Effect::StartTerminal(_))),
        "the editor is no terminal to start"
    );
    assert_eq!(focused_window(&editing_it), window);
    assert_eq!(editing_it.state().content.windows.tabs().len(), 1);
    assert_eq!(editing_it.state().content.focus, Area::Console);
    let back = editing_it.send(edit());
    assert_eq!(active(&back), Some(readme()));
    assert_eq!(focused_window(&back), window);
}

#[test]
fn the_editor_on_a_file_no_viewer_here_shows_stays_the_editor() {
    let code = document_work()
        .send(show(editing("/r/a/main.rs")))
        .send(edit());
    assert_eq!(active(&code), Some(editing("/r/a/main.rs")));
    let remote = document_work()
        .send(Msg::OnWorkMachine(here()))
        .send(show(editing("/r/a/README.md")))
        .send(edit());
    assert_eq!(active(&remote), Some(editing("/r/a/README.md")));
}

#[test]
fn only_a_text_file_s_viewer_and_the_editor_switch() {
    let picture = document_work()
        .send(show(Tab::Viewer(here(), "/r/a/shot.png".into())))
        .send(edit());
    assert_eq!(
        active(&picture),
        Some(Tab::Viewer(here(), "/r/a/shot.png".into()))
    );
    assert!(picture.last_effects().is_empty());
    let session = document_work().send(show(session_tab("a"))).send(edit());
    assert_eq!(active(&session), Some(session_tab("a")));
}

#[test]
fn an_editor_that_quits_leaves_its_windows_on_the_file_s_viewer_or_closes_them() {
    let quit = |run: Scenario, path: &str| {
        run.send(Msg::EditorQuit {
            environment: here(),
            path: path.into(),
        })
    };
    let document = quit(
        document_work().send(show(editing("/r/a/README.md"))),
        "/r/a/README.md",
    );
    assert_eq!(active(&document), Some(readme()));
    let code = quit(
        document_work()
            .send(show(session_tab("a")))
            .send(show(editing("/r/a/main.rs"))),
        "/r/a/main.rs",
    );
    assert!(!shown(&code).contains(&editing("/r/a/main.rs")));
    assert!(shown(&code).contains(&session_tab("a")));
}

#[test]
fn a_driven_session_shown_places_the_middle_at_the_worktree_its_folder_is_in_or_else_its_folder() {
    let run = Scenario::new()
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))))
        .send(drives([
            driven("a").dir("/r/a/sub"),
            driven("b").dir("/elsewhere"),
        ]))
        .send(show(session_tab("a")));
    assert_eq!(run.state().content.place, place("/r/a"));
    let run = run.send(show(session_tab("b")));
    assert_eq!(run.state().content.place, place("/elsewhere"));
}

#[test]
fn a_kept_session_s_tab_comes_back_once_its_server_lists_it_and_only_then() {
    let tab = session_tab("a");
    let listed_work = Scenario::new()
        .send(opened(Some(tab.clone())))
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))));
    assert_eq!(
        active(&listed_work),
        None,
        "its server has listed nothing yet"
    );
    let back = listed_work.send(drives([driven("a")]));
    assert_eq!(active(&back), Some(tab));
    assert_eq!(back.state().content.place, place("/r/a"));
    let forgotten = Scenario::new()
        .send(opened(Some(session_tab("a"))))
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))))
        .send(drives([driven("b")]));
    assert_eq!(active(&forgotten), None, "a session no longer listed");
}

#[test]
fn a_kept_session_s_tab_waiting_for_its_server_is_kept_for_the_next_run_as_it_was() {
    let tab = session_tab("a");
    let mut windows = Content::default();
    windows.open(tab);
    let run = Scenario::new()
        .send(opened_with(&windows))
        .event(snapshot().listed(listed().terminal(shell(7, "/r/a"))));
    assert!(
        !run.effects()
            .iter()
            .any(|e| matches!(e, Effect::KeepContent(kept) if *kept != windows.kept(kept_name))),
        "{:?}",
        run.effects()
    );
}

#[test]
fn going_into_a_worktree_s_row_where_a_session_works_opens_that_session() {
    let run = with_a_worktree().send(drives([driven("a").dir("/r/sub")]));
    let row = first_worktree(&run);
    let run = run
        .send(Msg::TreeFold {
            row: row.clone(),
            open: true,
        })
        .send(Msg::OpenRow {
            item: row,
            how: Some(Opening::Existing),
            take_keys: true,
        });
    assert_eq!(active(&run), Some(session_tab("a")));
    assert_eq!(run.state().content.focus, Area::Console);
}
