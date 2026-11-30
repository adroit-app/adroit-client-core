//! What the details panel gathers from the conversation of the session
//! shown, the same for every client: the links, files and images it brought
//! up, the prompts it was given and the subagents it ran, and its totals.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use adroit_model::links::{self, ImageFile, Kind as LinkKind, Link, Links, Prompt, Touch};
use adroit_model::subagents::{Agent, Standing, Step};
use adroit_protocol::Role;
use regex::Regex;

use super::Shot;
use crate::conversation::{Conversation, Part, Tool, TurnStatus};

/// What the panel gathered from a conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gathered {
    /// Each group newest first. It names no peers: those were read from
    /// transcripts the conversation's events do not carry.
    pub links: Links,
    /// The images, newest first: those the messages carry, with a small
    /// copy, and the image files it came across, with none, as nothing here
    /// reads a file.
    pub shots: Vec<Shot>,
    pub stats: Stats,
}

/// What a conversation comes to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    pub model: Option<String>,
    /// Summed over the turns that told them; none until one did.
    pub tokens: Option<Tokens>,
    /// Summed over the turns that told it, in US dollars.
    pub cost_usd: Option<f64>,
    /// When the user last said something, in milliseconds since the Unix
    /// epoch.
    pub last_user_ms: Option<u64>,
    pub user_turns: u64,
    pub tool_calls: u64,
    /// The tokens the context holds and the most it can, as the latest turn
    /// that told both said.
    pub context: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
}

/// What `conversation`, of a session working in `dir`, brought up and comes
/// to.
pub fn gathered(conversation: &Conversation, dir: &Path) -> Gathered {
    let mut out = Gathered {
        stats: stats(conversation),
        ..Gathered::default()
    };
    let mut prompts = Vec::new();
    // Oldest first, so a later mention moves a link to the front.
    let mut seen = Seen::default();
    for part in conversation.parts() {
        match part {
            Part::Message(message) => {
                for (title, url) in urls(&message.text) {
                    seen.url(url, title);
                }
                for (n, (media_type, data)) in message.images.iter().enumerate() {
                    seen.shots.push(Shot::message(
                        &message.id,
                        n,
                        Some(Arc::from(format!("data:{media_type};base64,{data}"))),
                    ));
                }
                if message.role == Role::User && !message.text.trim().is_empty() {
                    prompts.push(Prompt {
                        turn: prompts.len() as u64 + 1,
                        text: message.text.clone(),
                        at_ms: None,
                    });
                }
            }
            Part::Tool(tool) => {
                for (path, touch) in files(tool) {
                    seen.file(&absolute(&path, dir), touch);
                }
                if let Some(agent) = subagent(tool, conversation.parts()) {
                    out.links.agents.push(agent);
                }
            }
            Part::Turn(_) | Part::Ask(_) | Part::Other { .. } => {}
        }
    }
    prompts.reverse();
    out.links.prompts = prompts;
    out.links.agents.reverse();
    seen.fill(&mut out);
    out
}

/// The links as they were met, oldest first, each once at its latest
/// mention.
#[derive(Default)]
struct Seen {
    links: Vec<Link>,
    images: Vec<ImageFile>,
    shots: Vec<Shot>,
}

impl Seen {
    fn url(&mut self, url: String, title: Option<String>) {
        let kind = match links::artifact_id(&url) {
            Some(_) => LinkKind::Artifact,
            None => LinkKind::Url,
        };
        let title = title.or_else(|| self.taken(&url).and_then(|l| l.title));
        self.links.push(Link {
            kind,
            target: url,
            title,
            line: None,
        });
    }

    fn file(&mut self, path: &str, touch: Touch) {
        if links::is_image(path) {
            let touch = self
                .images
                .iter()
                .position(|f| f.path == path)
                .map(|at| self.images.remove(at).touch)
                .map_or(touch, |was| was.max(touch));
            self.shots.retain(|s| s.key != path);
            self.images.push(ImageFile {
                path: path.to_string(),
                touch,
                at_ms: None,
            });
            self.shots.push(Shot::file(path, touch, None, None));
            return;
        }
        let touch = match self.taken(path).map(|l| l.kind) {
            Some(LinkKind::File(was)) => was.max(touch),
            _ => touch,
        };
        self.links.push(Link {
            kind: LinkKind::File(touch),
            target: path.to_string(),
            title: None,
            line: None,
        });
    }

    /// The link to `target` met before, taken out to be met again.
    fn taken(&mut self, target: &str) -> Option<Link> {
        let at = self.links.iter().position(|l| l.target == target)?;
        Some(self.links.remove(at))
    }

    fn fill(self, out: &mut Gathered) {
        for link in self.links.into_iter().rev() {
            match link.kind {
                LinkKind::Artifact => out.links.artifacts.push(link),
                LinkKind::Url => out.links.urls.push(link),
                LinkKind::File(_) => out.links.files.push(link),
            }
        }
        out.links.images = self.images.into_iter().rev().collect();
        out.shots = self.shots.into_iter().rev().collect();
    }
}

/// The web addresses `text` names, in order, each with the title a Markdown
/// link gives it.
fn urls(text: &str) -> Vec<(Option<String>, String)> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\[([^\]\n]+)\]\((https?://[^\s)]+)\)|https?://[^\s<>"'`)\]]+"#)
            .expect("the address pattern is valid")
    });
    URL.captures_iter(text)
        .map(|c| match (c.get(1), c.get(2)) {
            (Some(title), Some(url)) => (Some(title.as_str().to_string()), url.as_str()),
            _ => (None, c.get(0).map_or("", |m| m.as_str())),
        })
        .map(|(title, url)| {
            let url = url.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            (title, url.to_string())
        })
        .collect()
}

/// The files `tool` read or changed, by how: those its input names to a tool
/// that reads or writes files, and those its diffs change.
fn files(tool: &Tool) -> Vec<(String, Touch)> {
    let named = match tool.name.to_ascii_lowercase().as_str() {
        "read" | "view" => Some(Touch::Read),
        "edit" | "multiedit" | "write" | "notebookedit" => Some(Touch::Edited),
        _ => None,
    };
    let input = named.into_iter().flat_map(|touch| {
        ["file_path", "notebook_path", "path"]
            .into_iter()
            .filter_map(|key| tool.input.get(key)?.as_str())
            .take(1)
            .map(move |path| (path.to_string(), touch))
    });
    let diffs = tool.diffs.iter().map(|d| (d.path.clone(), Touch::Edited));
    input.chain(diffs).collect()
}

/// `path` as an absolute path, a relative one taken from `dir`. Both are the
/// server's, written as it writes them, so they are joined as text rather
/// than by the rules of the computer the window runs on.
fn absolute(path: &str, dir: &Path) -> String {
    if path.starts_with('/') {
        return path.to_string();
    }
    let dir = dir.to_string_lossy();
    format!("{}/{path}", dir.trim_end_matches('/'))
}

/// The subagent `tool` started, as the tool calls under it tell of it, for
/// a call of Claude Code's `Task` or `Agent` tool.
fn subagent(tool: &Tool, parts: &[Part]) -> Option<Agent> {
    if tool.parent.is_some() || !matches!(tool.name.as_str(), "Task" | "Agent") {
        return None;
    }
    let text = |key: &str| {
        tool.input
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let mut steps: Vec<Step> = parts
        .iter()
        .filter_map(|p| match p {
            Part::Tool(t) if t.parent.as_deref() == Some(tool.id.as_str()) => Some(Step::Tool {
                name: t.name.clone(),
                about: about(t),
            }),
            _ => None,
        })
        .collect();
    if let Some(report) = tool.output.as_ref().filter(|o| !o.is_empty()) {
        steps.push(Step::Said(report.clone()));
    }
    Some(Agent {
        call: tool.id.clone(),
        id: None,
        description: text("description").unwrap_or_default(),
        title: None,
        kind: text("subagent_type"),
        prompt: text("prompt").unwrap_or_default(),
        standing: match (&tool.output, tool.failed) {
            (None, _) => Standing::Running,
            (Some(_), true) => Standing::Failed,
            (Some(_), false) => Standing::Done,
        },
        started_ms: None,
        ended_ms: None,
        steps,
    })
}

/// What a tool call was about, in a line: the first of its input's usual
/// fields it has.
fn about(tool: &Tool) -> String {
    [
        "description",
        "command",
        "file_path",
        "path",
        "pattern",
        "url",
    ]
    .into_iter()
    .find_map(|key| tool.input.get(key)?.as_str())
    .and_then(|s| s.lines().next())
    .unwrap_or_default()
    .to_string()
}

/// What `conversation` comes to: its turns' usage summed, its context as
/// last told, and how many prompts and tool calls it holds.
fn stats(conversation: &Conversation) -> Stats {
    let mut stats = Stats {
        model: conversation.model.clone(),
        last_user_ms: conversation.last_user_ms,
        ..Stats::default()
    };
    for part in conversation.parts() {
        match part {
            Part::Turn(turn) => {
                let TurnStatus::Ended(Some(usage)) = &turn.status else {
                    continue;
                };
                let tokens = stats.tokens.get_or_insert_default();
                tokens.input += usage.input_tokens;
                tokens.output += usage.output_tokens;
                tokens.cached += usage.cache_read_tokens;
                if let Some(cost) = usage.cost_usd {
                    *stats.cost_usd.get_or_insert(0.0) += cost;
                }
                if let (Some(used), Some(limit)) = (usage.context_tokens, usage.context_limit) {
                    stats.context = Some((used, limit));
                }
            }
            Part::Message(m) if m.role == Role::User => stats.user_turns += 1,
            Part::Tool(_) => stats.tool_calls += 1,
            _ => {}
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use adroit_protocol::{Content, EventKind, FileDiff, SessionEvent, Usage};
    use serde_json::json;

    use super::*;
    use crate::details::Source;

    fn told(kinds: Vec<EventKind>) -> Conversation {
        let mut conversation = Conversation::default();
        for (n, kind) in kinds.into_iter().enumerate() {
            conversation.apply(&SessionEvent {
                seq: n as u64 + 1,
                at: 1000 * (n as u64 + 1),
                kind,
            });
        }
        conversation
    }

    fn said(message: &str, role: Role, content: Vec<Content>) -> Vec<EventKind> {
        std::iter::once(EventKind::MessageStarted {
            message: message.into(),
            role,
        })
        .chain(content.into_iter().map(|content| EventKind::MessageDelta {
            message: message.into(),
            content,
        }))
        .chain([EventKind::MessageEnded {
            message: message.into(),
        }])
        .collect()
    }

    fn text(text: &str) -> Content {
        Content::Text { text: text.into() }
    }

    fn called(tool: &str, name: &str, input: serde_json::Value) -> EventKind {
        EventKind::ToolCalled {
            tool: tool.into(),
            parent: None,
            name: name.into(),
            input,
        }
    }

    fn finished(tool: &str, diffs: &[&str]) -> EventKind {
        EventKind::ToolFinished {
            tool: tool.into(),
            output: String::new(),
            failed: false,
            diffs: diffs
                .iter()
                .map(|path| FileDiff {
                    path: path.to_string(),
                    patch: String::new(),
                    created: false,
                    deleted: false,
                })
                .collect(),
        }
    }

    fn targets(links: &[Link]) -> Vec<&str> {
        links.iter().map(|l| l.target.as_str()).collect()
    }

    fn of(kinds: Vec<EventKind>) -> Gathered {
        gathered(&told(kinds), Path::new("/w"))
    }

    #[test]
    fn the_addresses_said_in_messages_are_its_links_newest_first_each_once() {
        let got = of([
            said(
                "u1",
                Role::User,
                vec![text("see https://a.dev/x, and https://b.dev.")],
            ),
            said(
                "a1",
                Role::Assistant,
                vec![text(
                    "Read [the guide](https://c.dev/guide) and https://a.dev/x",
                )],
            ),
        ]
        .concat());
        assert_eq!(
            targets(&got.links.urls),
            ["https://a.dev/x", "https://c.dev/guide", "https://b.dev"]
        );
        assert_eq!(got.links.urls[1].title.as_deref(), Some("the guide"));
        assert!(got.links.urls.iter().all(|l| l.kind == LinkKind::Url));
    }

    #[test]
    fn a_claude_ai_artifact_is_listed_apart_from_the_other_addresses() {
        let got = of(said(
            "a1",
            Role::Assistant,
            vec![text(
                "Published https://claude.ai/artifact/abc and https://a.dev",
            )],
        ));
        assert_eq!(
            targets(&got.links.artifacts),
            ["https://claude.ai/artifact/abc"]
        );
        assert_eq!(targets(&got.links.urls), ["https://a.dev"]);
    }

    #[test]
    fn the_files_its_tools_read_and_the_files_their_diffs_change_are_its_files() {
        let got = of(vec![
            called("t1", "Read", json!({ "file_path": "/w/src/main.rs" })),
            finished("t1", &[]),
            called("t2", "Bash", json!({ "command": "cargo fmt" })),
            finished("t2", &["src/lib.rs"]),
            called("t3", "Edit", json!({ "file_path": "/w/src/main.rs" })),
            finished("t3", &["/w/src/main.rs"]),
        ]);
        assert_eq!(
            targets(&got.links.files),
            ["/w/src/main.rs", "/w/src/lib.rs"]
        );
        assert_eq!(got.links.files[0].kind, LinkKind::File(Touch::Edited));
        assert_eq!(got.links.files[1].kind, LinkKind::File(Touch::Edited));
    }

    #[test]
    fn a_file_read_again_after_it_was_edited_still_says_it_was_edited() {
        let got = of(vec![
            called("t1", "Write", json!({ "file_path": "/w/a.md" })),
            called("t2", "Read", json!({ "file_path": "/w/a.md" })),
        ]);
        assert_eq!(got.links.files.len(), 1);
        assert_eq!(got.links.files[0].kind, LinkKind::File(Touch::Edited));
    }

    #[test]
    fn the_images_a_message_carries_are_listed_with_a_small_copy_of_their_own() {
        let got = of(said(
            "u1",
            Role::User,
            vec![
                text("what is this?"),
                Content::Image {
                    media_type: "image/png".into(),
                    data: "iVBOR".into(),
                },
            ],
        ));
        assert_eq!(got.shots.len(), 1);
        assert_eq!(
            got.shots[0].source,
            Source::Message {
                message: "u1".into()
            }
        );
        assert_eq!(
            got.shots[0].thumb.as_deref(),
            Some("data:image/png;base64,iVBOR")
        );
    }

    #[test]
    fn an_image_file_named_only_by_its_path_is_listed_without_a_small_copy() {
        let got = of(vec![called(
            "t1",
            "Read",
            json!({ "file_path": "/w/plot.png" }),
        )]);
        assert_eq!(
            got.shots,
            [Shot::file("/w/plot.png", Touch::Read, None, None)]
        );
        assert_eq!(got.links.images.len(), 1);
        assert!(
            got.links.files.is_empty(),
            "an image is not among the files"
        );
    }

    #[test]
    fn the_images_are_listed_newest_first() {
        let got = of([
            said(
                "u1",
                Role::User,
                vec![Content::Image {
                    media_type: "image/png".into(),
                    data: "a".into(),
                }],
            ),
            vec![called("t1", "Read", json!({ "file_path": "/w/b.png" }))],
        ]
        .concat());
        let keys: Vec<&str> = got.shots.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys[0], "/w/b.png");
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn what_the_user_said_in_each_turn_are_its_prompts_newest_first() {
        let got = of([
            said("u1", Role::User, vec![text("first")]),
            said("a1", Role::Assistant, vec![text("ok")]),
            said("u2", Role::User, vec![text("second")]),
        ]
        .concat());
        let prompts: Vec<(u64, &str)> = got
            .links
            .prompts
            .iter()
            .map(|p| (p.turn, p.text.as_str()))
            .collect();
        assert_eq!(prompts, [(2, "second"), (1, "first")]);
    }

    #[test]
    fn a_task_call_is_a_subagent_standing_as_the_call_does_with_the_calls_under_it_as_steps() {
        let mut kinds = vec![
            called(
                "task1",
                "Task",
                json!({ "description": "look around", "prompt": "find it", "subagent_type": "Explore" }),
            ),
            EventKind::ToolCalled {
                tool: "t2".into(),
                parent: Some("task1".into()),
                name: "Grep".into(),
                input: json!({ "pattern": "fn main" }),
            },
        ];
        let running = of(kinds.clone());
        assert_eq!(running.links.agents.len(), 1);
        let agent = &running.links.agents[0];
        assert_eq!(
            (
                agent.call.as_str(),
                agent.description.as_str(),
                agent.prompt.as_str()
            ),
            ("task1", "look around", "find it")
        );
        assert_eq!(agent.kind.as_deref(), Some("Explore"));
        assert_eq!(agent.standing, Standing::Running);
        assert_eq!(
            agent.steps,
            [Step::Tool {
                name: "Grep".into(),
                about: "fn main".into()
            }]
        );
        kinds.push(EventKind::ToolFinished {
            tool: "task1".into(),
            output: "found".into(),
            failed: false,
            diffs: Vec::new(),
        });
        let done = of(kinds);
        assert_eq!(done.links.agents[0].standing, Standing::Done);
        assert_eq!(
            done.links.agents[0].steps.last(),
            Some(&Step::Said("found".into()))
        );
    }

    #[test]
    fn the_totals_sum_the_turns_usage_and_the_context_is_the_latest_told() {
        let ended = |turn: &str, usage: Usage| EventKind::TurnEnded {
            turn: turn.into(),
            usage: Some(usage),
        };
        let conversation = told(
            [
                vec![EventKind::TurnStarted { turn: "t1".into() }],
                said("u1", Role::User, vec![text("go")]),
                vec![
                    called("x", "Bash", json!({})),
                    ended(
                        "t1",
                        Usage {
                            input_tokens: 10,
                            output_tokens: 5,
                            cache_read_tokens: 100,
                            cost_usd: Some(0.25),
                            context_tokens: Some(1000),
                            context_limit: Some(200_000),
                            ..Usage::default()
                        },
                    ),
                    EventKind::TurnStarted { turn: "t2".into() },
                ],
                said("u2", Role::User, vec![text("again")]),
                vec![ended(
                    "t2",
                    Usage {
                        input_tokens: 1,
                        output_tokens: 2,
                        cost_usd: Some(0.5),
                        ..Usage::default()
                    },
                )],
            ]
            .concat(),
        );
        let stats = gathered(&conversation, Path::new("/w")).stats;
        assert_eq!(
            stats.tokens,
            Some(Tokens {
                input: 11,
                output: 7,
                cached: 100
            })
        );
        assert_eq!(stats.cost_usd, Some(0.75));
        assert_eq!(stats.context, Some((1000, 200_000)));
        assert_eq!((stats.user_turns, stats.tool_calls), (2, 1));
        assert_eq!(stats.last_user_ms, conversation.last_user_ms);
        assert!(stats.last_user_ms.is_some());
    }

    #[test]
    fn a_conversation_whose_turns_told_no_usage_has_no_totals_or_context() {
        let stats = of(said("u1", Role::User, vec![text("go")])).stats;
        assert_eq!(stats.tokens, None);
        assert_eq!(stats.cost_usd, None);
        assert_eq!(stats.context, None);
    }
}
