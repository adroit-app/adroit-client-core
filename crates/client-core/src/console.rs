//! The console as the window holds it: where its keys go, whether they pass
//! on to the program or are read in the reader.

pub mod keys;
pub mod reader;
pub mod route;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use adroit_model::Key;

use crate::actions::{Action, Steps};
use crate::content::{Area, Tab};
use crate::effect::Effect;
use crate::keymap::{Context, Step};
use crate::msg::Msg;
use crate::overlay;
use crate::state::ViewState;
use crate::tree::nav;
use crate::update::step;
use reader::{Edge, Exit};
use route::Typed;

/// A repeating binding just run: a key its keys before the last begin a
/// binding with, to an action stepping through the same, runs it alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Repeat {
    pub before: Vec<Key>,
    pub steps: Steps,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConsoleView {
    /// The keys pressed so far of a binding not complete yet.
    pub pending: Vec<Key>,
    /// The repeating a repeating binding just run began, until another key.
    pub repeat: Option<Repeat>,
    /// Whether the next key goes to the program as it is.
    pub send_next: bool,
    /// Whether the console passes every key on to the program it shows.
    pub direct: bool,
    /// Whether the console is read in its reader.
    pub reading: bool,
    /// The key the reader took last, for the second key of `gg`.
    pub read_last: Option<Key>,
    /// Whether the prompt's Neovim runs.
    pub prompt_runs: bool,
    /// Where the keys were and what was shown when last looked at.
    seen: Option<(Area, Option<Tab>)>,
    /// What was shown when the reading was last looked at.
    read_for: Option<Option<Tab>>,
}

/// What the window knows of its programs when a key is pressed, which the
/// view state does not hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Probe {
    /// The focused window's program has a pane here.
    pub pane: bool,
    /// That program scrolls what it shows itself, as it takes the mouse.
    pub scrolls_itself: bool,
    /// The console's reader, while it runs.
    pub reader: Option<ReaderAt>,
    /// The prompt's Neovim is inserting.
    pub inserting: bool,
    /// How many rows the console's terminal has.
    pub rows: u16,
}

/// Where the console's reader is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReaderAt {
    /// It is in its normal mode.
    pub normal: bool,
    pub edge: Edge,
}

/// Where text typed or pasted now goes. A dialog open types in its own
/// field, or takes no text; the console of a session the server drives has
/// no program to take it, so it is written in the prompt.
pub fn text_goes(state: &ViewState) -> Typed {
    if overlay::takes_text_away(&overlay::holding(
        &state.overlays,
        &state.picker,
        &state.chrome,
    )) {
        return Typed::Nowhere;
    }
    match (state.content.focus, state.content.active()) {
        (Area::Console, Some(Tab::Driven(..))) => Typed::Prompt,
        (area, _) => route::typed_into(area),
    }
}

/// A key pressed, where the keys are now.
pub(crate) fn press(state: &mut ViewState, key: Key, probe: Probe) -> Vec<Effect> {
    if overlay::holder(state).is_some() {
        return overlay::press(state, key);
    }
    if let Some(effects) = crate::prompt::image_key(state, &key) {
        return effects;
    }
    let area = state.content.focus;
    let pane = probe.pane && area == Area::Console;
    let drawn = area == Area::Console && matches!(state.content.active(), Some(Tab::Driven(..)));
    if drawn && crate::driven::takes_first(state, &key) {
        state.console.pending.clear();
        return crate::driven::press(state, vec![key]);
    }
    // Any key but one that repeats ends the repeating.
    let repeat = state.console.repeat.take();
    let console = &mut state.console;
    // Passing every key on holds the keyboard, Ctrl-q included, until
    // Escape.
    if console.direct && !route::app_key(&key) {
        if pane {
            return match keys::direct_key(&key) {
                Some(k) => vec![Effect::PaneKey(k)],
                None => {
                    state.console.direct = false;
                    Vec::new()
                }
            };
        }
        console.direct = false;
    }
    if console.send_next && !route::app_key(&key) {
        console.send_next = false;
        if !pane {
            return Vec::new();
        }
        return vec![Effect::PaneKey(key)];
    }
    // Reading, the keys are the reader's, but for those that begin a
    // global binding and those that leave it from its normal mode: Escape,
    // q and G for the live console, i, a and o for the prompt. A key taken
    // as global is only global: the console's binding of it is for the live
    // console.
    let mut windowing = false;
    if area == Area::Console
        && state.console.reading
        && let Some(reader) = probe.reader
    {
        let console = &state.console;
        windowing = !console.pending.is_empty()
            || route::app_key(&key)
            || state.chrome.keymap.resolve(&[Context::Global], &[], &key) != Step::Nothing
            || repeated(state, &[Context::Global], repeat.as_ref(), &key).is_some();
        if !windowing {
            // A console that takes every key has no prompt to write in: the
            // keys that would write one go back to it live instead.
            match reader::exit(&key, reader.normal) {
                Some(Exit::Live | Exit::Prompt) => return leave_reading(&mut state.console),
                // Held with Ctrl, Enter is what it is without: it was meant
                // for the prompt, where it sends.
                None => {
                    let key = route::plain_enter(key);
                    return read(&mut state.console, key, reader, probe.scrolls_itself);
                }
            }
        }
    }
    // A shell takes every key but the window's own.
    let passing = pane;
    let contexts = route::filing(
        route::contexts(
            area,
            state.content.active(),
            passing,
            windowing,
            probe.inserting,
        ),
        area,
        matches!(state.tree.selected, Some(nav::Item::File { .. })),
    );
    let seq = std::mem::take(&mut state.console.pending);
    if seq.is_empty()
        && let Some(action) = repeated(state, &contexts, repeat.as_ref(), &key)
    {
        state.console.repeat = repeat;
        return vec![Effect::PerformKey(action, key)];
    }
    let action = match state.chrome.keymap.resolve(&contexts, &seq, &key) {
        Step::Wait => {
            state.console.pending = seq.into_iter().chain(Some(key)).collect();
            return Vec::new();
        }
        Step::Run(action) => {
            if let Some(steps) = action.steps()
                && !seq.is_empty()
            {
                state.console.repeat = Some(Repeat { before: seq, steps });
            }
            action
        }
        Step::Nothing => {
            // A session Adroit draws moves in Vim's grammar over its
            // conversation with every key its console does not bind.
            if drawn {
                return crate::driven::press(state, seq.into_iter().chain(Some(key)).collect());
            }
            // A key that ends no binding is the area's to take, unless it
            // broke off a sequence.
            if !seq.is_empty() {
                return Vec::new();
            }
            return match area {
                _ if passing => vec![Effect::PaneKey(key)],
                Area::Prompt => vec![Effect::PromptKey(key)],
                _ => Vec::new(),
            };
        }
    };
    if action == Action::KeysHelp {
        return crate::chrome::open_keys_help(&mut state.chrome, contexts);
    }
    vec![Effect::PerformKey(action, key)]
}

/// The action `key` runs after the keys before it of `repeat`, looked up in
/// `contexts`, when it steps through what they stepped through. A key held
/// with Ctrl does not mean what it means without here: the prefix pressed
/// again begins a sequence rather than completing one.
fn repeated(
    state: &ViewState,
    contexts: &[Context],
    repeat: Option<&Repeat>,
    key: &Key,
) -> Option<Action> {
    let repeat = repeat?;
    match state
        .chrome
        .keymap
        .resolve_as_bound(contexts, &repeat.before, key)
    {
        Step::Run(action) if action.steps() == Some(repeat.steps) => Some(action),
        _ => None,
    }
}

/// A key the reader takes. A program that scrolls what it shows itself, as
/// Claude Code on the alternate screen does, leaves nothing scrolled off to
/// read: moving past the reader's first or last line scrolls the program,
/// and the reader follows what it then shows. `gg` scrolls it to its start,
/// and moves there too.
fn read(console: &mut ConsoleView, key: Key, at: ReaderAt, scrolls_itself: bool) -> Vec<Effect> {
    let previous = console.read_last.replace(key.clone());
    let program = at.normal && scrolls_itself;
    if program && let Some(to) = reader::to_start(&key, previous.as_ref()) {
        return vec![Effect::PaneScrollKey(to), Effect::ReaderKey(key)];
    }
    if program && let Some(by) = reader::past_edge(&key, at.edge) {
        return vec![Effect::PaneWheel(by)];
    }
    vec![Effect::ReaderKey(key)]
}

/// The console no longer read. A session left scrolled back would show its
/// jump-to-bottom line live, moving with its layout: it is returned to its
/// latest output.
fn leave_reading(console: &mut ConsoleView) -> Vec<Effect> {
    console.reading = false;
    console.read_last = None;
    vec![Effect::ConsoleLive]
}

/// Text typed, or pasted, where the keys are now; it breaks off a sequence
/// of keys begun.
pub(crate) fn text(state: &mut ViewState, text: String, pasted: bool) -> Vec<Effect> {
    state.console.pending.clear();
    state.console.repeat = None;
    if state.content.focus == Area::Console && crate::driven::type_text(state, &text) {
        return Vec::new();
    }
    match text_goes(state) {
        Typed::Prompt => {
            let mut effects = step(state, Msg::Focus(Area::Prompt));
            effects.push(Effect::PromptText { text, pasted });
            effects
        }
        Typed::Program => vec![Effect::PaneText { text, pasted }],
        Typed::Nowhere => Vec::new(),
    }
}

/// An image pasted: kept for the prompt, which takes the keys as it does for
/// text, or handed to the console's program as an empty paste, as a terminal
/// hands on an image paste, for it to read the image off the clipboard
/// itself.
pub(crate) fn image(state: &mut ViewState, mime: String, data: String) -> Vec<Effect> {
    state.console.pending.clear();
    state.console.repeat = None;
    match text_goes(state) {
        Typed::Prompt => {
            let mut effects = step(state, Msg::Focus(Area::Prompt));
            effects.push(Effect::KeepImage { mime, data });
            effects
        }
        Typed::Program => vec![Effect::PaneText {
            text: String::new(),
            pasted: true,
        }],
        Typed::Nowhere => Vec::new(),
    }
}

/// Files dropped: the images among them kept for the prompt, as a pasted
/// image is. A program in the console gets nothing: it has no clipboard to
/// read them off.
pub(crate) fn dropped(state: &mut ViewState, paths: Vec<PathBuf>) -> Vec<Effect> {
    let images: Vec<PathBuf> = paths
        .into_iter()
        .filter(|path| crate::prompt::images::is_image(path))
        .collect();
    if images.is_empty() || text_goes(state) != Typed::Prompt {
        return Vec::new();
    }
    state.console.pending.clear();
    state.console.repeat = None;
    let mut effects = step(state, Msg::Focus(Area::Prompt));
    effects.push(Effect::KeepImageFiles(images));
    effects
}

/// The keys came into the prompt from elsewhere: the console stops being
/// read.
pub(crate) fn prompt_entered(state: &mut ViewState) -> Vec<Effect> {
    leave_reading(&mut state.console)
}

pub(crate) fn update(state: &mut ViewState, msg: Msg) -> Vec<Effect> {
    match msg {
        Msg::Key { key, probe } => press(state, key, *probe),
        Msg::Text { text, pasted } => self::text(state, text, pasted),
        Msg::ImagePasted { mime, data } => image(state, mime, data),
        Msg::FilesDropped(paths) => dropped(state, paths),
        msg => set(&mut state.console, msg),
    }
}

/// What the console is told of itself.
fn set(console: &mut ConsoleView, msg: Msg) -> Vec<Effect> {
    match msg {
        Msg::SequenceDropped => {
            console.pending.clear();
            console.repeat = None;
        }
        Msg::ConsoleSendNext => console.send_next = true,
        Msg::ConsolePassEveryKey => console.direct = true,
        Msg::ReadingStarted => console.reading = true,
        Msg::ReaderQuit => return leave_reading(console),
        Msg::PromptRuns(runs) => console.prompt_runs = runs,
        msg => unreachable!("not the console's: {msg:?}"),
    }
    Vec::new()
}

/// Keys meant for one area do not carry over to another: a sequence begun
/// in the sidebar would otherwise complete as a console binding after a
/// click there.
pub(crate) fn keep_to_area(state: &mut ViewState) {
    let now = (state.content.focus, state.content.active().cloned());
    let console = &mut state.console;
    if console.seen.as_ref() == Some(&now) {
        return;
    }
    // Every key passed on goes to the one session it was started for: shown
    // something else, as when that session ends, they would go where the
    // user did not choose to type.
    let shown_before = console.seen.as_ref().map(|(_, shown)| shown);
    if now.0 != Area::Console || shown_before.is_some_and(|shown| *shown != now.1) {
        console.direct = false;
    }
    console.pending.clear();
    console.send_next = false;
    console.seen = Some(now);
}

/// Another tab shown is shown live.
pub(crate) fn live_when_shown(state: &mut ViewState) {
    let now = state.content.active().cloned();
    let console = &mut state.console;
    if console.read_for.as_ref() == Some(&now) {
        return;
    }
    console.read_for = Some(now);
    console.reading = false;
}
