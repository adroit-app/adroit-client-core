use adroit_model::Key;
use adroit_protocol::{
    Content, EventKind, Question, Reply, Role, SessionEvent, SessionReply, SessionRequest,
    SessionSummary, SessionsReply,
};

use super::*;
use crate::actions::Action;
use crate::console::Probe;
use crate::content::Area;
use crate::msg::Msg;
use crate::scenario::Scenario;
use crate::testing::{REPO, here, show, snapshot, worktree};
use crate::tree::nav::Item;

fn summary(id: &str, dir: &str) -> SessionSummary {
    SessionSummary {
        id: id.into(),
        agent: "codex".into(),
        dir: dir.into(),
        name: Some(format!("{id}-name")),
        conversation: None,
        running: true,
        working: false,
        waiting: false,
        last: 0,
        ..Default::default()
    }
}

fn listed(sessions: Vec<SessionSummary>) -> Msg {
    Msg::Sessions {
        environment: here(),
        reply: SessionsReply::Listed { sessions },
    }
}

fn changed(session: SessionSummary) -> Msg {
    Msg::Sessions {
        environment: here(),
        reply: SessionsReply::Changed { session },
    }
}

fn replied(id: &str, reply: SessionReply) -> Msg {
    Msg::Driven {
        environment: here(),
        session: id.into(),
        reply,
    }
}

fn event(id: &str, seq: u64, kind: EventKind) -> Msg {
    replied(id, SessionReply::Event(SessionEvent { seq, at: 0, kind }))
}

fn tab(id: &str) -> Tab {
    Tab::Driven(here(), id.into())
}

fn key(name: &str) -> Msg {
    Msg::Key {
        key: Key::new(name),
        probe: Box::new(Probe::default()),
    }
}

fn perform(action: Action) -> Msg {
    Msg::Perform {
        action,
        key: None,
        probe: Box::new(Probe::default()),
    }
}

/// The host's first word, listing the worktree `a` of [`REPO`] with the
/// shell 1 running there, which keeps it listed.
fn worktree_a() -> crate::testing::SnapshotBuilder {
    snapshot().listed(
        crate::testing::listed()
            .worktree(worktree(format!("{REPO}/a"), REPO, "main"))
            .terminal(crate::testing::shell(1, format!("{REPO}/a"))),
    )
}

/// A window whose host lists the worktree `a`, and whose server drives `d`
/// in a folder of that worktree, shown with the keys in its console.
fn window() -> Scenario {
    Scenario::new()
        .event(worktree_a())
        .send(listed(vec![summary("d", &format!("{REPO}/a/sub"))]))
        .send(show(tab("d")))
        .send(Msg::Focus(Area::Console))
}

/// Said by the assistant as one whole message.
fn said(id: &str, from: u64, message: &str, text: &str) -> Vec<Msg> {
    vec![
        event(
            id,
            from,
            EventKind::MessageStarted {
                message: message.into(),
                role: Role::Assistant,
            },
        ),
        event(
            id,
            from + 1,
            EventKind::MessageDelta {
                message: message.into(),
                content: Content::Text { text: text.into() },
            },
        ),
        event(
            id,
            from + 2,
            EventKind::MessageEnded {
                message: message.into(),
            },
        ),
    ]
}

fn drives(effects: &[Effect]) -> Vec<SessionRequest> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Drive { request, .. } => Some(request.clone()),
            _ => None,
        })
        .collect()
}

fn asked() -> EventKind {
    EventKind::Asked {
        ask: "k".into(),
        question: Question::Permission {
            tool: "Bash".into(),
            summary: "rm -rf target".into(),
        },
    }
}

#[test]
fn a_listing_holds_every_session_listed_and_a_change_adds_or_updates_one() {
    let run = Scenario::new()
        .send(listed(vec![summary("d", "/w"), summary("e", "/w")]))
        .send(changed(SessionSummary {
            working: true,
            ..summary("e", "/w")
        }))
        .send(changed(summary("f", "/v")));
    let ids: Vec<&str> = run
        .state()
        .driven
        .of(&here())
        .map(|d| d.summary.id.as_str())
        .collect();
    assert_eq!(ids, ["d", "e", "f"]);
    assert!(run.state().driven.get(&here(), "e").unwrap().working());
    let run = run.send(listed(vec![summary("f", "/v")]));
    let ids: Vec<&str> = run
        .state()
        .driven
        .of(&here())
        .map(|d| d.summary.id.as_str())
        .collect();
    assert_eq!(ids, ["f"]);
}

#[test]
fn a_session_no_longer_listed_stays_while_a_window_shows_it() {
    let run = window().send(listed(Vec::new()));
    assert!(run.state().driven.get(&here(), "d").is_some());
}

#[test]
fn a_session_sits_under_the_worktree_its_folder_is_in_and_one_elsewhere_last() {
    let run = window().send(listed(vec![
        summary("d", &format!("{REPO}/a/sub")),
        summary("e", "/elsewhere"),
    ]));
    let rows = run.state().tree.rows();
    assert!(
        rows.iter().any(|r| {
            *r == Item::Gathered(Box::new(Item::Driven(
                here(),
                format!("{REPO}/a").into(),
                "d".into(),
            )))
        }),
        "{rows:?}"
    );
    assert_eq!(
        rows.last(),
        Some(&Item::Driven(here(), "/elsewhere".into(), "e".into()))
    );
}

#[test]
fn a_session_shown_has_its_events_asked_for_once_on_each_connection() {
    let run = window();
    let follows = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|e| matches!(e, Effect::Follow { .. }))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        follows(run.effects()),
        [Effect::Follow {
            environment: here(),
            session: "d".into(),
            from: 1,
        }]
    );
    let run = run.send_all(said("d", 1, "m", "hi"));
    assert!(follows(run.last_effects()).is_empty());
    let run = run.send(listed(vec![summary("d", &format!("{REPO}/a/sub"))]));
    assert_eq!(
        follows(run.last_effects()),
        [Effect::Follow {
            environment: here(),
            session: "d".into(),
            from: 4,
        }]
    );
}

#[test]
fn events_build_the_conversation_and_a_truncated_log_starts_it_over() {
    let run = window().send_all(said("d", 1, "m", "hello"));
    let conversation = &run.state().driven.get(&here(), "d").unwrap().conversation;
    assert_eq!(conversation.parts().len(), 1);
    assert_eq!(conversation.seq(), 3);
    let run = run.send(replied("d", SessionReply::Truncated { first: 10 }));
    let conversation = &run.state().driven.get(&here(), "d").unwrap().conversation;
    assert!(conversation.parts().is_empty());
}

#[test]
fn the_console_s_keys_move_over_the_conversation_and_yank() {
    let run = window()
        .send_all(said("d", 1, "m1", "first"))
        .send_all(said("d", 4, "m2", "second"))
        .send(key("G"))
        .send(key("y"));
    assert_eq!(
        run.last_effects(),
        [Effect::Copy {
            text: "second".into(),
            done: "Yanked".into(),
        }]
    );
    let run = run.send(key("g")).send(key("g")).send(key("y"));
    assert!(matches!(
        run.last_effects(),
        [Effect::Copy { text, .. }] if text == "first"
    ));
}

#[test]
fn a_search_is_typed_at_the_foot_of_the_console_and_enter_goes_to_it() {
    let run = window()
        .send_all(said("d", 1, "m1", "apple"))
        .send_all(said("d", 4, "m2", "banana"))
        .send(key("/"));
    assert_eq!(
        run.state().driven.get(&here(), "d").unwrap().line,
        Some(Line::Search(String::new()))
    );
    let run = run.send_all(["b", "a", "n", "Enter"].map(key));
    let driven = run.state().driven.get(&here(), "d").unwrap();
    assert_eq!(driven.line, None);
    assert_eq!(driven.keys.at.part, 1);
}

#[test]
fn an_open_ask_is_answered_from_the_keys_and_elsewhere_a_writes_the_prompt() {
    let run = window().send(event("d", 1, asked())).send(key("a"));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Answer { ask, reply: Reply::Allow { always: false }, .. }] if ask == "k"
    ));
    let run = window().send_all(said("d", 1, "m", "text")).send(key("a"));
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::PromptWrite, Key::new("a"))]
    );
}

#[test]
fn an_ask_for_input_takes_the_text_typed_at_the_foot_of_the_console() {
    let run = window()
        .send(event(
            "d",
            1,
            EventKind::Asked {
                ask: "k".into(),
                question: Question::Input {
                    prompt: "Name?".into(),
                },
            },
        ))
        .send_all(["i", "o", "k", "Enter"].map(key));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Answer { reply: Reply::Text { text }, .. }] if text == "ok"
    ));
}

#[test]
fn the_tui_is_asked_for_only_while_the_session_is_idle() {
    let run = window()
        .send(event("d", 1, EventKind::TurnStarted { turn: "t".into() }))
        .send(perform(Action::SessionTui));
    assert!(drives(run.last_effects()).is_empty());
    let run = window().send(perform(Action::SessionTui));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Tui { .. }]
    ));
}

/// The window showing `d` open in its agent's TUI, in the terminal 7.
fn in_tui() -> Scenario {
    let run = window().send(perform(Action::SessionTui));
    let Some(SessionRequest::Tui { id }) = drives(run.last_effects()).pop() else {
        panic!("no TUI asked for");
    };
    let run = run.send(replied(
        "d",
        SessionReply::Tui {
            id,
            dir: "/w".into(),
            command: vec!["codex".into(), "resume".into(), "c".into()],
        },
    ));
    assert_eq!(
        run.last_effects(),
        [Effect::RunTui {
            environment: here(),
            session: "d".into(),
            dir: "/w".into(),
            command: vec!["codex".into(), "resume".into(), "c".into()],
        }]
    );
    run.send(Msg::TuiOpened {
        environment: here(),
        session: "d".into(),
        terminal: 7,
    })
}

#[test]
fn a_session_open_in_its_tui_takes_nothing_and_goes_on_under_its_driver_when_it_ends() {
    let run = in_tui()
        .send(event("d", 1, asked()))
        .send(Msg::Focus(Area::Console))
        .send(key("a"));
    assert!(drives(run.last_effects()).is_empty());
    let run = run.send(Msg::ShellClosed {
        environment: here(),
        id: 7,
    });
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Start { agent, dir, .. }] if agent == "codex" && dir == &format!("{REPO}/a/sub")
    ));
    assert_eq!(run.state().driven.get(&here(), "d").unwrap().tui, None);
}

#[test]
fn a_tui_that_did_not_start_gives_the_session_back_to_its_driver() {
    let run = window().send(perform(Action::SessionTui));
    let Some(SessionRequest::Tui { id }) = drives(run.last_effects()).pop() else {
        panic!("no TUI asked for");
    };
    let run = run
        .send(replied(
            "d",
            SessionReply::Tui {
                id,
                dir: "/w".into(),
                command: vec!["codex".into()],
            },
        ))
        .send(Msg::TuiFailed {
            environment: here(),
            session: "d".into(),
            error: "no such program".into(),
        });
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Start { .. }]
    ));
}

#[test]
fn interrupt_and_stop_go_to_the_session_shown_once_its_end_is_confirmed() {
    let run = window().send(perform(Action::SessionInterrupt));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Interrupt { .. }]
    ));
    let asked = run.send(perform(Action::SessionStop));
    assert!(drives(asked.last_effects()).is_empty());
    let run = asked.send(Msg::ConfirmAnswer(true));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Stop { .. }]
    ));
}

#[test]
fn a_conversation_is_caught_up_once_the_log_it_asked_for_has_arrived() {
    let caught_up = |run: &Scenario| run.state().driven.get(&here(), "d").unwrap().caught_up;
    let run = window();
    assert!(!caught_up(&run));
    let run = run.send(replied("d", SessionReply::CaughtUp { last: 0 }));
    assert!(caught_up(&run));
    let run = run.send(listed(vec![summary("d", &format!("{REPO}/a/sub"))]));
    assert!(!caught_up(&run));
}

#[test]
fn a_session_stands_waiting_before_working_and_done_once_its_driver_ended() {
    use crate::attention::{State, Wait};
    let state = |run: &Scenario| run.state().driven.get(&here(), "d").unwrap().state();
    let run = window();
    assert_eq!(state(&run), State::Idle);
    let run = run.send(event("d", 1, EventKind::TurnStarted { turn: "t".into() }));
    assert_eq!(state(&run), State::Working);
    let run = run.send(event("d", 2, asked()));
    assert_eq!(state(&run), State::Waiting(Wait::Permission));
    let run = window().send(changed(SessionSummary {
        running: false,
        ..summary("d", &format!("{REPO}/a/sub"))
    }));
    assert_eq!(state(&run), State::Done);
}

#[test]
fn text_an_input_method_gives_goes_into_the_line_typed_at_the_foot() {
    let run = window()
        .send_all(said("d", 1, "m", "日本語のテキスト"))
        .send(key("/"))
        .send(Msg::Text {
            text: "日本".into(),
            pasted: false,
        });
    assert_eq!(
        run.state().driven.get(&here(), "d").unwrap().line,
        Some(Line::Search("日本".into()))
    );
}

fn written(text: &str, tab: Tab) -> Vec<Msg> {
    vec![
        Msg::PromptSend,
        Msg::PromptTaken(Box::new(crate::prompt::send::Taken {
            tab: Some(tab),
            text: text.into(),
            ..Default::default()
        })),
    ]
}

#[test]
fn a_prompt_written_for_a_session_goes_to_it_and_is_sent_once_it_is_answered() {
    let run = window().send_all(written("do it", tab("d")));
    let Some(SessionRequest::Prompt {
        id, text, delivery, ..
    }) = drives(run.last_effects()).pop()
    else {
        panic!("no prompt sent: {:?}", run.last_effects());
    };
    assert_eq!((text.as_str(), delivery), ("do it", None));
    assert!(
        !run.last_effects()
            .iter()
            .any(|e| matches!(e, Effect::Host { .. })),
        "{:?}",
        run.last_effects()
    );
    let run = run.send(replied("d", SessionReply::Done { id }));
    assert!(run.last_effects().contains(&Effect::PromptSent));
}

#[test]
fn a_prompt_a_session_refuses_is_put_back() {
    let run = window().send_all(written("do it", tab("d")));
    let Some(SessionRequest::Prompt { id, .. }) = drives(run.last_effects()).pop() else {
        panic!("no prompt sent");
    };
    let run = run.send(replied(
        "d",
        SessionReply::Failed {
            id,
            error: "the session does not run".into(),
        },
    ));
    assert!(
        run.last_effects()
            .iter()
            .any(|e| matches!(e, Effect::PromptRestore { .. })),
        "{:?}",
        run.last_effects()
    );
}

#[test]
fn a_prompt_mid_turn_steers_it() {
    let run = window()
        .send(event("d", 1, EventKind::TurnStarted { turn: "t".into() }))
        .send_all(written("also this", tab("d")));
    assert!(matches!(
        drives(run.last_effects()).as_slice(),
        [SessionRequest::Prompt {
            delivery: Some(adroit_protocol::Delivery::Steer),
            ..
        }]
    ));
}

/// A draft opened on the worktree `a`, with the keys in the prompt.
fn drafted() -> Scenario {
    Scenario::new()
        .event(worktree_a())
        .send(Msg::TreeSelect(Some(Item::Worktree(
            here(),
            format!("{REPO}/a").into(),
        ))))
        .send(Msg::Focus(Area::Sidebar))
        .send(perform(Action::SessionNew))
}

#[test]
fn a_draft_starts_a_driven_session_with_its_first_prompt_in_its_worktree() {
    let run = drafted();
    let draft = run.state().content.active().cloned().unwrap();
    assert!(matches!(draft, Tab::Draft { .. }), "{draft:?}");
    let run = run.send_all(written("name: Fix it\nmake the tests pass", draft));
    let requests = drives(run.last_effects());
    assert!(
        matches!(
            requests.as_slice(),
            [
                SessionRequest::Start {
                    dir,
                    name: Some(name),
                    profile: None,
                    permissions: None,
                    scratch: false,
                    ..
                },
                SessionRequest::Prompt { text, .. },
            ] if dir == &format!("{REPO}/a")
                && name == "fix-it"
                && text == "make the tests pass"
        ),
        "{requests:?}"
    );
    assert!(matches!(
        run.state().content.active(),
        Some(Tab::Driven(..))
    ));
}

#[test]
fn a_scratch_draft_starts_its_session_in_a_folder_of_its_own() {
    let run = Scenario::new()
        .event(worktree_a())
        .send(perform(Action::SessionScratch));
    let draft = run.state().content.active().cloned().unwrap();
    let run = run.send_all(written("look around", draft));
    assert!(
        matches!(
            drives(run.last_effects()).as_slice(),
            [
                SessionRequest::Start { scratch: true, .. },
                SessionRequest::Prompt { .. }
            ]
        ),
        "{:?}",
        run.last_effects()
    );
}

#[test]
fn a_draft_named_as_a_session_there_is_called_by_a_name_of_its_own() {
    let run = drafted().send(listed(vec![SessionSummary {
        name: Some("fix-it".into()),
        ..summary("d", &format!("{REPO}/a"))
    }]));
    let draft = run.state().content.active().cloned().unwrap();
    let run = run.send_all(written("name: Fix it\nagain", draft));
    assert!(
        matches!(
            drives(run.last_effects()).as_slice(),
            [SessionRequest::Start { name: Some(name), .. }, ..] if name == "fix-it-2"
        ),
        "{:?}",
        run.last_effects()
    );
}

#[test]
fn images_attached_go_with_the_prompt_once_the_window_reads_them() {
    let run = window().send_all(vec![
        Msg::PromptSend,
        Msg::PromptTaken(Box::new(crate::prompt::send::Taken {
            tab: Some(tab("d")),
            text: "see this".into(),
            images: vec!["/kept/1.png".into(), "/kept/2.png".into()],
            ..Default::default()
        })),
    ]);
    assert!(
        matches!(
            run.last_effects(),
            [Effect::DrivePrompt { request: SessionRequest::Prompt { text, .. }, images, .. }]
                if text == "see this" && images.len() == 2
        ),
        "{:?}",
        run.last_effects()
    );
    let run = run.send(Msg::PromptWent(false));
    assert!(
        run.last_effects()
            .iter()
            .any(|e| matches!(e, Effect::PromptRestore { images, .. } if images.len() == 2)),
        "{:?}",
        run.last_effects()
    );
}

#[test]
fn the_console_s_own_keys_run_its_actions() {
    let shifted = Key {
        shift: true,
        ..Key::new("T")
    };
    let run = window().send(Msg::Key {
        key: shifted.clone(),
        probe: Box::new(Probe::default()),
    });
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::SessionTui, shifted)]
    );
}

/// What `run` told the user, outside the window, of sessions that started
/// waiting.
fn told_waiting(run: &Scenario) -> Vec<(String, String)> {
    run.effects()
        .iter()
        .filter_map(|e| match e {
            Effect::NotifyWaiting(waiting) => Some(waiting.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// A window whose settings say `settings`, whose server first lists `d`
/// idle and `w` waiting.
fn waiting_window(settings: &str) -> Scenario {
    Scenario::new()
        .event(crate::config::testing::configured(settings))
        .send(listed(vec![
            summary("d", "/w"),
            SessionSummary {
                waiting: true,
                ..summary("w", "/w")
            },
        ]))
}

#[test]
fn a_session_that_starts_waiting_is_told_of_by_its_title_and_what_it_waits_for() {
    let run = waiting_window("notify_waiting = true\n");
    assert!(
        told_waiting(&run).is_empty(),
        "found waiting, not seen to start"
    );
    let run = run.send(changed(SessionSummary {
        waiting: true,
        ..summary("d", "/w")
    }));
    assert_eq!(
        told_waiting(&run),
        [("d-name".to_string(), "waiting for input".to_string())]
    );
    let again = run.send(changed(SessionSummary {
        waiting: true,
        ..summary("d", "/w")
    }));
    assert_eq!(told_waiting(&again).len(), 1, "told once");
}

#[test]
fn a_session_asking_for_permission_is_told_of_as_waiting_on_a_permission_prompt() {
    let run = waiting_window("notify_waiting = true\n").send(event("d", 1, asked()));
    assert_eq!(
        told_waiting(&run),
        [("d-name".to_string(), "permission prompt".to_string())]
    );
}

#[test]
fn nothing_is_told_of_waiting_unless_the_settings_ask() {
    let run = waiting_window("").send(changed(SessionSummary {
        waiting: true,
        ..summary("d", "/w")
    }));
    assert!(told_waiting(&run).is_empty());
}

#[test]
fn a_session_is_named_by_its_code_and_knows_the_code_of_the_one_that_started_it() {
    let run = Scenario::new().send(listed(vec![SessionSummary {
        code: Some("k7f3".into()),
        parent: Some("a2b3".into()),
        ..summary("d", "/w")
    }]));
    let d = run.state().driven.get(&here(), "d").unwrap();
    assert_eq!(d.code().map(|c| c.to_string()).as_deref(), Some("k7f3"));
    assert_eq!(d.parent().map(|c| c.to_string()).as_deref(), Some("a2b3"));
    let bare = run.send(listed(vec![summary("d", "/w")]));
    assert_eq!(bare.state().driven.get(&here(), "d").unwrap().code(), None);
}

#[test]
fn a_start_asks_for_the_profile_and_permissions_chosen_for_its_draft() {
    const PROFILES: &str = "profile = \"claude\"\n[[profiles]]\nid = \"claude\"\nagent = \"claude\"\n[[profiles]]\nid = \"work\"\nname = \"Work\"\nagent = \"claude\"\nhome = \"/w\"\n";
    let draft = Tab::draft(here(), format!("{REPO}/a"));
    let run =
        Scenario::new()
            .event(worktree_a().with(|w| {
                w.config.settings = Some(crate::config::testing::settings_file(PROFILES))
            }))
            .send(show(draft.clone()))
            .send(Msg::DraftOptions {
                tab: Some(draft.clone()),
                options: crate::content::DraftOptions {
                    profile: Some("work".parse().unwrap()),
                    permissions: adroit_model::AgentPermissions::ReadOnly,
                    ..Default::default()
                },
            })
            .send_all(written("look", draft));
    assert!(
        matches!(
            drives(run.last_effects()).as_slice(),
            [
                SessionRequest::Start {
                    profile: Some(profile),
                    permissions: Some(adroit_model::AgentPermissions::ReadOnly),
                    ..
                },
                ..
            ] if profile == "work"
        ),
        "{:?}",
        run.last_effects()
    );
}

#[test]
fn a_session_its_server_lets_go_of_is_gone_with_the_windows_that_show_it() {
    let run = window().send(Msg::Sessions {
        environment: here(),
        reply: SessionsReply::Removed { id: "d".into() },
    });
    assert!(run.state().driven.get(&here(), "d").is_none());
    assert!(
        !run.state()
            .content
            .windows
            .shown()
            .into_iter()
            .any(|t| *t == tab("d")),
        "{:?}",
        run.state().content.windows.shown()
    );
}
