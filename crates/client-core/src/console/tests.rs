use crate::testing::here;
use adroit_model::Key;

use super::*;
use crate::actions::Action;
use crate::content::Area;
use crate::effect::Effect;
use crate::keymap::Context;
use crate::msg::Msg;
use crate::scenario::Scenario;
use crate::testing::{driven, drives, listed, session_tab, shell, show, snapshot};

fn terminal(id: u128) -> Tab {
    Tab::Terminal(here(), id)
}

/// A window whose host lists the shells 1 and 2, showing 1, its console
/// having the keys.
fn window() -> Scenario {
    Scenario::new()
        .event(
            snapshot().listed(
                listed()
                    .terminal(shell(1, "/r/a"))
                    .terminal(shell(2, "/r/a")),
            ),
        )
        .send(show(terminal(1)))
        .send(Msg::Focus(Area::Console))
}

/// A window whose server drives the session `a`, shown with the keys in its
/// console.
fn drawn() -> Scenario {
    Scenario::new()
        .event(snapshot().listed(listed()))
        .send(drives([driven("a")]))
        .send(show(session_tab("a")))
        .send(Msg::Focus(Area::Console))
}

fn with_pane() -> Probe {
    Probe {
        pane: true,
        ..Default::default()
    }
}

fn press(key: Key, probe: Probe) -> Msg {
    Msg::Key {
        key,
        probe: Box::new(probe),
    }
}

fn key(name: &str) -> Msg {
    press(Key::new(name), with_pane())
}

fn reading(normal: bool, line: usize, scrolls_itself: bool) -> Probe {
    Probe {
        pane: true,
        scrolls_itself,
        reader: Some(ReaderAt {
            normal,
            edge: Edge {
                line,
                lines: 40,
                page: 10,
            },
        }),
        inserting: false,
        ..Probe::default()
    }
}

#[test]
fn passing_every_key_sends_them_as_they_are_until_escape() {
    let run = window().send_all([Msg::ConsolePassEveryKey, ctrl_q()]);
    assert_eq!(run.last_effects(), [Effect::PaneKey(Key::new("q").ctrl())]);
    let run = run.send(press(Key::new("c").ctrl(), with_pane()));
    assert_eq!(run.last_effects(), [Effect::PaneKey(Key::new("Escape"))]);
    let run = run.send(key("Escape"));
    assert!(run.last_effects().is_empty());
    assert!(!run.state().console.direct);
}

#[test]
fn passing_every_key_stops_when_the_shell_they_went_to_closes_or_another_tab_is_shown() {
    let run = window().send_all([
        Msg::ConsolePassEveryKey,
        key("x"),
        Msg::ShellClosed {
            environment: here(),
            id: 1,
        },
    ]);
    assert_ne!(run.state().content.active(), Some(&terminal(1)));
    assert!(!run.state().console.direct);
    let shown_next = window()
        .send(Msg::ConsolePassEveryKey)
        .send(show(terminal(2)));
    assert!(!shown_next.state().console.direct);
}

#[test]
fn passing_every_key_stops_without_a_program_to_pass_them_to() {
    let run = window().send_all([
        Msg::ConsolePassEveryKey,
        press(Key::new("x"), Probe::default()),
    ]);
    assert!(!run.state().console.direct);
}

#[test]
fn the_next_key_alone_goes_to_the_shell_as_it_is_though_it_begins_a_binding() {
    let run = window().send_all([Msg::ConsoleSendNext, ctrl_q()]);
    assert_eq!(run.last_effects(), [Effect::PaneKey(Key::new("q").ctrl())]);
    assert!(!run.state().console.send_next);
    let run = run.send(ctrl_q());
    assert!(run.last_effects().is_empty());
    assert_eq!(run.state().console.pending, [Key::new("q").ctrl()]);
}

#[test]
fn a_binding_waits_for_its_next_key_and_runs_with_the_key_that_ended_it() {
    let run = window().send(ctrl_q());
    assert_eq!(run.state().console.pending, [Key::new("q").ctrl()]);
    let run = run.send(key("s"));
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::WindowSplit, Key::new("s"))]
    );
    assert!(run.state().console.pending.is_empty());
}

#[test]
fn keys_begun_in_one_area_do_not_carry_over_to_another() {
    let run = window().send_all([
        Msg::ConsolePassEveryKey,
        Msg::ConsoleSendNext,
        press(Key::new("q").ctrl(), Probe::default()),
    ]);
    let run = run.send(Msg::Focus(Area::Sidebar));
    let console = &run.state().console;
    assert!(console.pending.is_empty());
    assert!(!console.send_next);
    assert!(!console.direct);
}

#[test]
fn read_the_console_takes_its_keys_and_leaves_with_its_own() {
    let run = || window().send(Msg::ReadingStarted);
    // (key, where the reader is, the program scrolls itself, effects)
    let cases = [
        (
            "j",
            reading(true, 5, false),
            vec![Effect::ReaderKey(Key::new("j"))],
        ),
        ("k", reading(true, 0, true), vec![Effect::PaneWheel(1)]),
        (
            "k",
            reading(true, 0, false),
            vec![Effect::ReaderKey(Key::new("k"))],
        ),
        (
            "q",
            reading(false, 0, true),
            vec![Effect::ReaderKey(Key::new("q"))],
        ),
        ("q", reading(true, 5, true), vec![Effect::ConsoleLive]),
    ];
    for (name, probe, want) in cases {
        let after = run().send(press(Key::new(name), probe.clone()));
        assert_eq!(after.last_effects(), want, "{name} {probe:?}");
    }
    let left = run().send(press(Key::new("q"), reading(true, 5, true)));
    assert!(!left.state().console.reading);
    let top = run()
        .send(press(Key::new("g"), reading(true, 5, true)))
        .send(press(Key::new("g"), reading(true, 5, true)));
    assert_eq!(
        top.last_effects(),
        [
            Effect::PaneScrollKey(Key::new("Home").ctrl()),
            Effect::ReaderKey(Key::new("g"))
        ]
    );
    // A global binding is the window's while the console is read.
    let split = run()
        .send(press(Key::new("q").ctrl(), reading(true, 5, true)))
        .send(press(Key::new("s"), reading(true, 5, true)));
    assert_eq!(
        split.last_effects(),
        [Effect::PerformKey(Action::WindowSplit, Key::new("s"))]
    );
}

#[test]
fn the_reader_quitting_shows_the_console_live_again() {
    let run = window().send(Msg::ReadingStarted).send(Msg::ReaderQuit);
    assert!(!run.state().console.reading);
    assert_eq!(run.last_effects(), [Effect::ConsoleLive]);
}

#[test]
fn another_tab_shown_is_shown_live() {
    let run = window().send(Msg::ReadingStarted).send(show(terminal(2)));
    assert!(!run.state().console.reading);
}

#[test]
fn a_shell_takes_every_key_and_the_prompt_takes_those_it_does_not_bind() {
    let run = window().send(key("i"));
    assert_eq!(run.last_effects(), [Effect::PaneKey(Key::new("i"))]);
    let prompt = drawn().send_all([Msg::Focus(Area::Prompt), key("x")]);
    assert_eq!(prompt.last_effects(), [Effect::PromptKey(Key::new("x"))]);
}

#[test]
fn the_keys_help_key_opens_the_help_for_where_the_keys_are() {
    let run = drawn().send_all([Msg::Focus(Area::Prompt), key("F1")]);
    assert_eq!(
        run.state().chrome.keys_help,
        Some(vec![Context::Prompt, Context::Global])
    );
}

#[test]
fn coming_into_the_prompt_stops_reading_the_console() {
    let run = drawn()
        .send(Msg::ReadingStarted)
        .send(Msg::Focus(Area::Prompt));
    assert!(run.last_effects().contains(&Effect::ConsoleLive));
    assert!(!run.state().console.reading);
}

#[test]
fn text_where_the_prompt_has_the_keys_is_written_there_and_an_image_kept_for_it() {
    let text = |pasted| Msg::Text {
        text: "hi".into(),
        pasted,
    };
    let in_prompt = || drawn().send(Msg::Focus(Area::Prompt));
    let run = in_prompt().send(text(true));
    assert_eq!(run.state().content.focus, Area::Prompt);
    assert_eq!(
        run.last_effects().last(),
        Some(&Effect::PromptText {
            text: "hi".into(),
            pasted: true
        })
    );
    let direct = window().send_all([Msg::ConsolePassEveryKey, text(false)]);
    assert_eq!(
        direct.last_effects(),
        [Effect::PaneText {
            text: "hi".into(),
            pasted: false
        }]
    );
    let held = in_prompt().send_all([Msg::PickerOpen, text(false)]);
    assert!(held.last_effects().is_empty());
    let image = |run: Scenario| {
        run.send(Msg::ImagePasted {
            mime: "image/png".into(),
            data: "AA==".into(),
        })
    };
    assert_eq!(
        image(in_prompt()).last_effects().last(),
        Some(&Effect::KeepImage {
            mime: "image/png".into(),
            data: "AA==".into()
        })
    );
    assert_eq!(
        image(window()).last_effects(),
        [Effect::PaneText {
            text: String::new(),
            pasted: true
        }]
    );
}

#[test]
fn text_typed_or_an_image_pasted_in_a_driven_session_s_console_goes_to_the_prompt_with_the_keys() {
    let typed = drawn().send(Msg::Text {
        text: "hi".into(),
        pasted: false,
    });
    assert_eq!(typed.state().content.focus, Area::Prompt);
    assert_eq!(
        typed.last_effects().last(),
        Some(&Effect::PromptText {
            text: "hi".into(),
            pasted: false
        })
    );
    let pasted = drawn().send(Msg::ImagePasted {
        mime: "image/png".into(),
        data: "AA==".into(),
    });
    assert_eq!(pasted.state().content.focus, Area::Prompt);
    assert_eq!(
        pasted.last_effects().last(),
        Some(&Effect::KeepImage {
            mime: "image/png".into(),
            data: "AA==".into()
        })
    );
}

#[test]
fn image_files_dropped_on_the_prompt_are_kept_for_it_as_a_pasted_image_is() {
    let dropped = |paths: &[&str]| Msg::FilesDropped(paths.iter().map(Into::into).collect());
    let in_prompt = || drawn().send(Msg::Focus(Area::Prompt));
    let run = in_prompt().send(dropped(&["/a.PNG", "/notes.txt", "/b.jpeg", "/c"]));
    assert_eq!(run.state().content.focus, Area::Prompt);
    assert_eq!(
        run.last_effects().last(),
        Some(&Effect::KeepImageFiles(vec![
            "/a.PNG".into(),
            "/b.jpeg".into()
        ]))
    );
    for (why, run) in [
        ("no image", in_prompt().send(dropped(&["/notes.txt"]))),
        (
            "the picker open",
            in_prompt().send_all([Msg::PickerOpen, dropped(&["/a.png"])]),
        ),
    ] {
        assert!(run.last_effects().is_empty(), "{why}");
    }
    let shell = window().send(dropped(&["/a.png"]));
    assert!(shell.last_effects().is_empty());
    assert_eq!(shell.state().content.focus, Area::Console);
}

#[test]
fn text_or_a_menu_bar_entry_breaks_off_a_sequence_begun() {
    let begun = || window().send(ctrl_q());
    let typed = begun().send(Msg::Text {
        text: "hi".into(),
        pasted: false,
    });
    assert!(typed.state().console.pending.is_empty());
    let menu = begun().send(Msg::SequenceDropped);
    assert!(menu.state().console.pending.is_empty());
}

#[test]
fn a_command_key_runs_the_window_s_binding_while_a_shell_takes_every_key() {
    let stop = crate::keymap::Chord::parse("Mod+Backspace").unwrap().key();
    let run = window().send(press(stop.clone(), with_pane()));
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::SessionStop, stop)]
    );
}

fn ctrl_q() -> Msg {
    press(Key::new("q").ctrl(), with_pane())
}

/// The window with the user's own bindings in force.
fn bound(text: &str) -> Scenario {
    window().send(Msg::KeysRead(crate::config::testing::keys_file(text)))
}

#[test]
fn ctrl_enter_in_the_console_read_is_enter() {
    let read = window()
        .send(Msg::ReadingStarted)
        .send(press(Key::new("Enter").ctrl(), reading(true, 5, false)));
    assert_eq!(read.last_effects(), [Effect::ReaderKey(Key::new("Enter"))]);
}

fn performed(run: &Scenario) -> Vec<Action> {
    run.effects()
        .iter()
        .filter_map(|e| match e {
            Effect::PerformKey(a, _) => Some(a.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_last_key_of_a_sequence_stepping_through_tabs_steps_again_alone() {
    let run = window().send_all([ctrl_q(), key("g"), key("t"), key("t")]);
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::TabNext, Key::new("t"))]
    );
    // Another key the same keys begin a repeating binding with steps too.
    let run = run.send(key("T"));
    assert_eq!(
        run.last_effects(),
        [Effect::PerformKey(Action::TabPrev, Key::new("T"))]
    );
}

#[test]
fn the_user_s_own_sequence_repeats_by_its_last_key_as_well() {
    let run = bound("[global]\n\"Ctrl+q ]\" = \"tab.next\"\n\"Ctrl+q [\" = \"tab.prev\"\n")
        .send_all([ctrl_q(), key("]"), key("]"), key("]"), key("[")]);
    assert_eq!(
        performed(&run),
        [
            Action::TabNext,
            Action::TabNext,
            Action::TabNext,
            Action::TabPrev
        ]
    );
}

#[test]
fn a_key_that_steps_through_something_else_ends_the_repeating() {
    // `Ctrl+q Ctrl+q` is `Ctrl+q q`, `window.next`, which repeats too: it
    // steps through the windows, not the tabs, so `Ctrl+q` begins a sequence.
    let run = bound("[global]\n\"Ctrl+q n\" = \"tab.next\"\n\"Ctrl+q p\" = \"tab.prev\"\n")
        .send_all([ctrl_q(), key("n"), ctrl_q(), key("n"), key("p")]);
    assert_eq!(
        performed(&run),
        [Action::TabNext, Action::TabNext, Action::TabPrev]
    );
}

#[test]
fn a_key_held_with_ctrl_repeats_only_as_it_is_bound() {
    // `Ctrl+q Ctrl+q` begun anew is `Ctrl+q q`, but after `Ctrl+q q` the
    // second `Ctrl+q` begins a sequence instead of stepping again.
    let run = bound("[global]\n\"Ctrl+q n\" = \"tab.next\"\n").send_all([
        ctrl_q(),
        key("q"),
        key("q"),
        ctrl_q(),
        key("n"),
    ]);
    assert_eq!(
        performed(&run),
        [Action::WindowNext, Action::WindowNext, Action::TabNext]
    );
}

#[test]
fn a_key_that_repeats_nothing_ends_the_repeating_and_does_what_it_does() {
    let run = window().send_all([ctrl_q(), key("}"), key("s")]);
    // `s` alone is no binding the shell's console looks up: the shell takes it.
    assert_eq!(run.last_effects(), [Effect::PaneKey(Key::new("s"))]);
    assert_eq!(run.state().console.repeat, None);
    let run = run.send(key("}"));
    assert_eq!(performed(&run), [Action::WorkspaceNext]);
}

#[test]
fn a_sequence_that_does_not_step_through_anything_does_not_repeat() {
    let run = window().send_all([ctrl_q(), key("s"), key("s")]);
    assert_eq!(performed(&run), [Action::WindowSplit]);
    assert_eq!(run.state().console.repeat, None);
}

#[test]
fn text_typed_ends_the_repeating() {
    let run = window().send_all([
        ctrl_q(),
        key("}"),
        Msg::Text {
            text: "}".into(),
            pasted: false,
        },
    ]);
    assert_eq!(run.state().console.repeat, None);
}

#[test]
fn the_keys_repeat_while_the_last_key_is_pressed_again() {
    let run = window().send_all([ctrl_q(), key("}")]);
    assert_eq!(
        run.state().console.repeat.as_ref().map(|r| &r.before[..]),
        Some(&[Key::new("q").ctrl()][..])
    );
}

#[test]
fn a_shell_s_console_read_is_left_for_the_live_console_by_the_keys_that_write_a_prompt() {
    let run = || window().send(Msg::ReadingStarted);
    let read = run().send(press(Key::new("j"), reading(true, 5, false)));
    assert_eq!(read.last_effects(), [Effect::ReaderKey(Key::new("j"))]);
    let left = run().send(press(Key::new("i"), reading(true, 5, false)));
    assert_eq!(left.last_effects(), [Effect::ConsoleLive]);
    assert!(!left.state().console.reading);
}
