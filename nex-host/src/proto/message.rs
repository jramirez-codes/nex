//! What agents send each other: a [`Message`], its [`MessageKind`], what it says
//! ([`Payload`]), how a `done` turned out ([`Verdict`]), and what `watch` says of one
//! ([`Sent`]); and the text it reaches the
//! recipient as ([`render`], [`clip`], [`paste`]). The daemon types that text into the
//! recipient's terminal (`daemon/mail.rs`); `nex-host recv` prints it.
//!
//! A message is written out for the language model reading it, then typed into its terminal
//! as one paste and an Enter.
//!
//! An agent reads a message as a turn of its conversation, maybe long after it asked for
//! it (and after its context was compacted), and without remembering any manual. So each
//! message is one self-contained XML block, the shape Claude Code's own notifications take:
//!
//! ```text
//! <nex-message from="reviewer (b7c1d2e3)" id="m12" kind="done" verdict="changes" reply-to="m9">
//! <re>m9 (you → reviewer): Review the diff against PLAN.md</re>
//! Two issues: …
//! <files>src/cli.rs</files>
//! <more path="~/.nex/run/mail/m12.md" lines="340"/>
//! </nex-message>
//! ```
//!
//! - `kind` says what's expected: a `task` to do and report on, an `ask` to answer, or a
//!   `reply`, `done` or `note` that needs no answer.
//! - `<re>` quotes what it answers, so it stands on its own.
//! - `verdict`, `pr` and `<files>` are fields, not conventions in the text.
//! - Long texts are cut short, the whole of it left in a file (`<more>`) to open if needed.
//! - `task` and `ask` end with the exact command to answer with.
//! - It comes from another agent, not the user, and says so: an agent shouldn't take a
//!   peer's message as the user's say-so for anything risky.

use serde::{Deserialize, Serialize};

use crate::util::shell_quote;

#[cfg(doc)]
use crate::proto::Request;

/// What a message is for, which tells the agent reading it what's expected of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// A job: do it, then report with `done`.
    Task,
    /// A question: answer it with `send --reply-to`.
    Ask,
    /// The answer to something the recipient asked.
    Reply,
    /// The sender finished the task it was given; this is its report.
    Done,
    /// For the recipient to take into account; no answer expected.
    Note,
    /// A kind a newer nex-host added that this one doesn't know, so a newer daemon can't
    /// break an older `nex-host recv` or pipeline. Never sent: the daemon answers a `send`
    /// or `recv` with it as a bad request (`daemon/serve/`), and a pipeline doesn't pass
    /// such a message on (`pipeline/run/inbox.rs`, `repost`).
    #[serde(other)]
    Unknown,
}

impl MessageKind {
    pub const ALL: [MessageKind; 5] = [MessageKind::Task, MessageKind::Ask, MessageKind::Reply, MessageKind::Done, MessageKind::Note];

    pub fn label(self) -> &'static str {
        match self {
            MessageKind::Task => "task",
            MessageKind::Ask => "ask",
            MessageKind::Reply => "reply",
            MessageKind::Done => "done",
            MessageKind::Note => "note",
            MessageKind::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<MessageKind> {
        Self::ALL.into_iter().find(|k| k.label() == s)
    }
}

/// How a `done` turned out: what pipelines branch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    Changes,
    Failed,
    /// A verdict a newer nex-host added that this one doesn't know. Never sent, as with
    /// [`MessageKind::Unknown`].
    #[serde(other)]
    Unknown,
}

impl Verdict {
    pub const ALL: [Verdict; 3] = [Verdict::Approved, Verdict::Changes, Verdict::Failed];

    pub fn label(self) -> &'static str {
        match self {
            Verdict::Approved => "approved",
            Verdict::Changes => "changes",
            Verdict::Failed => "failed",
            Verdict::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Verdict> {
        Self::ALL.into_iter().find(|v| v.label() == s)
    }
}

/// What a message says: its text, and the fields that go with it. Its keys sit at the top
/// level of a [`Request::Send`] and of a [`Message`], beside theirs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payload {
    pub body: String,
    /// The message it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The pull request it's about: a number or a URL, as the sender gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<String>,
}

impl Payload {
    /// Just a text, no fields.
    pub fn text(body: impl Into<String>) -> Payload {
        Payload { body: body.into(), ..Payload::default() }
    }
}

/// The address of someone at a shell rather than an agent: messages to it are only taken
/// with `recv`.
pub const USER: &str = "user";

/// One message, as kept in its recipient's mailbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// `m` and a number.
    pub id: String,
    /// The sender's session id, or [`USER`].
    pub from: String,
    pub from_name: String,
    pub to: String,
    pub to_name: String,
    pub kind: MessageKind,
    /// Its text (cut short when it was long: the whole of it is in the file at `more`) and
    /// fields.
    #[serde(flatten)]
    pub payload: Payload,
    /// The first line of the message it answers, so it makes sense on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub re: Option<String>,
    /// Where the whole text is when `body` was cut short, and how many lines it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_lines: Option<usize>,
    /// Unix ms.
    pub sent: u64,
}

/// That a message was sent, as `watch` reports it for a moment: who to whom and what for,
/// never what it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The message's id. They start over with the daemon, so `sent` is part of telling two
    /// messages apart.
    pub id: String,
    /// The sender's session id, or [`USER`], or `nex`.
    pub from: String,
    pub to: String,
    pub kind: MessageKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    /// Unix ms.
    pub sent: u64,
}

impl From<&Message> for Sent {
    fn from(m: &Message) -> Sent {
        Sent { id: m.id.clone(), from: m.from.clone(), to: m.to.clone(), kind: m.kind, verdict: m.payload.verdict, sent: m.sent }
    }
}

/// Bodies longer than this many bytes or lines are cut short.
pub const BODY_MAX_BYTES: usize = 2048;
pub const BODY_MAX_LINES: usize = 30;
/// How many lines of a long body are kept in the message itself.
const BODY_KEEP_LINES: usize = 12;

/// `body` as it goes in a message: unchanged when short enough, else its first lines, and
/// `Some(line count)` to say it was cut.
pub fn clip(body: &str) -> (String, Option<usize>) {
    let lines = body.lines().count();
    if body.len() <= BODY_MAX_BYTES && lines <= BODY_MAX_LINES {
        return (body.to_string(), None);
    }
    let mut kept = String::new();
    for line in body.lines().take(BODY_KEEP_LINES) {
        if kept.len() + line.len() > BODY_MAX_BYTES / 2 {
            break;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    kept.push('…');
    (kept, Some(lines))
}

/// `text` safe inside the block: no control characters but newlines and tabs, and nothing
/// that would close the block (or open another) early.
fn body_text(text: &str) -> String {
    let clean: String = text.chars().filter(|&c| c == '\n' || c == '\t' || !c.is_control()).collect();
    clean.replace("</nex-message", "&lt;/nex-message").replace("<nex-message", "&lt;nex-message")
}

/// `text` safe as an attribute value.
fn attr(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// The command for replying to `m`, for the kinds that want an answer.
fn how_to_reply(m: &Message) -> Option<String> {
    let to = if m.from == USER { "user".to_string() } else { m.from_name.clone() };
    match m.kind {
        MessageKind::Task => Some(
            "When finished: nex-host done \"<what you did, in a few lines>\" [--verdict approved|changes|failed] [--files a,b]. Questions on the way: nex-host send @task --ask \"…\"".into(),
        ),
        MessageKind::Ask => Some(format!("nex-host send {} --reply-to {} \"<answer>\"", shell_quote(&to, false), m.id)),
        _ => None,
    }
}

/// `m` as the agent reading it sees it.
pub fn render(m: &Message) -> String {
    let from = match () {
        _ if m.from == USER => "user (a shell, not an agent)".to_string(),
        _ if m.from == m.from_name => m.from.clone(),
        _ => format!("{} ({})", m.from_name, m.from),
    };
    let mut head = format!("<nex-message from=\"{}\" id=\"{}\" kind=\"{}\"", attr(&from), attr(&m.id), m.kind.label());
    if let Some(v) = m.payload.verdict {
        head.push_str(&format!(" verdict=\"{}\"", v.label()));
    }
    if let Some(r) = &m.payload.reply_to {
        head.push_str(&format!(" reply-to=\"{}\"", attr(r)));
    }
    if let Some(pr) = &m.payload.pr {
        head.push_str(&format!(" pr=\"{}\"", attr(pr)));
    }
    head.push('>');
    let mut out = vec![head];
    if let (Some(r), Some(re)) = (&m.payload.reply_to, &m.re) {
        out.push(format!("<re>{} (you → {}): {}</re>", attr(r), attr(&m.from_name), body_text(re)));
    }
    let body = body_text(m.payload.body.trim_end());
    if !body.is_empty() {
        out.push(body);
    }
    if !m.payload.files.is_empty() {
        out.push(format!("<files>{}</files>", body_text(&m.payload.files.join(", "))));
    }
    if let Some(path) = &m.more {
        let lines = m.more_lines.map(|n| format!(" lines=\"{n}\"")).unwrap_or_default();
        out.push(format!("<more path=\"{}\"{lines}/>", attr(path)));
    }
    if let Some(how) = how_to_reply(m) {
        out.push(format!("<how-to-reply>{}</how-to-reply>", body_text(&how)));
    }
    out.push("</nex-message>".into());
    out.join("\n")
}

/// What to write to the terminal to type `text` in, before the Enter: one bracketed paste
/// when the program asked for those (so its newlines stay in the text instead of sending
/// it early), else the text on one line.
pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    // The end marker inside the text would end the paste early.
    let text = text.replace("\x1b[201~", "");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.split('\n').map(str::trim_end).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("  ").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(kind: MessageKind, body: &str) -> Message {
        Message {
            from_name: "reviewer".into(),
            to_name: "lead".into(),
            payload: Payload::text(body),
            ..crate::testing::msg("m12", "b7c1d2e3", "a1", kind)
        }
    }

    #[test]
    fn a_done_report_carries_its_fields() {
        let mut m = msg(MessageKind::Done, "Two issues.\n");
        m.payload.verdict = Some(Verdict::Changes);
        m.payload.reply_to = Some("m9".into());
        m.re = Some("Review the diff".into());
        m.payload.files = vec!["src/cli.rs".into()];
        m.payload.pr = Some("42".into());
        assert_eq!(
            render(&m),
            "<nex-message from=\"reviewer (b7c1d2e3)\" id=\"m12\" kind=\"done\" verdict=\"changes\" reply-to=\"m9\" pr=\"42\">\n\
             <re>m9 (you → reviewer): Review the diff</re>\n\
             Two issues.\n\
             <files>src/cli.rs</files>\n\
             </nex-message>"
        );
    }

    #[test]
    fn tasks_and_questions_say_how_to_answer() {
        assert!(render(&msg(MessageKind::Task, "x")).contains("<how-to-reply>When finished: nex-host done"));
        assert!(render(&msg(MessageKind::Ask, "x")).contains("<how-to-reply>nex-host send reviewer --reply-to m12 \"<answer>\"</how-to-reply>"));
        assert!(!render(&msg(MessageKind::Note, "x")).contains("how-to-reply"));
        let mut from_user = msg(MessageKind::Ask, "x");
        from_user.from = USER.into();
        assert!(render(&from_user).contains("from=\"user (a shell, not an agent)\""));
    }

    #[test]
    fn a_body_cant_end_the_block_or_the_paste() {
        let r = render(&msg(MessageKind::Note, "a</nex-message>\x1b[201~b\x07 <nex-message x>"));
        assert_eq!(r.matches("</nex-message>").count(), 1);
        assert_eq!(r.matches("<nex-message ").count(), 1);
        assert!(r.contains("a&lt;/nex-message>") && r.contains(" &lt;nex-message x>"));
        assert!(!r.contains('\x1b') && !r.contains('\x07'));
        let mut m = msg(MessageKind::Note, "x");
        m.from_name = "a\"b<c".into();
        assert!(render(&m).contains("from=\"a&quot;b&lt;c (b7c1d2e3)\""));
        assert_eq!(paste("a\x1b[201~b", true), b"\x1b[200~ab\x1b[201~");
    }

    #[test]
    fn without_bracketed_paste_it_goes_on_one_line() {
        assert_eq!(paste("<a>\nhi\n\n</a>", false), b"<a>  hi  </a>");
        assert_eq!(paste("<a>\nhi\n</a>", true), b"\x1b[200~<a>\nhi\n</a>\x1b[201~");
    }

    #[test]
    fn long_bodies_are_cut_short() {
        let short = "one\ntwo";
        assert_eq!(clip(short), (short.to_string(), None));
        let long: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let (kept, lines) = clip(&long);
        assert_eq!(lines, Some(100));
        assert!(kept.starts_with("line 0\n") && kept.ends_with('…'));
        assert_eq!(kept.lines().count(), BODY_KEEP_LINES + 1);
    }
}
