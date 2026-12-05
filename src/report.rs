//! The list in the plugin's own chat: the user's questions nobody answered, each with a link to it and a button
//! that lets it go. One message, kept up to date in place by every look from what the looks found: it needs no
//! request of its own and nothing to press, and a change in place raises no notification. The chat is the
//! user's alone: the list has all chats' questions.

use std::collections::BTreeMap;

use mostik_plugin_api::limits::{MAX_POST, MAX_POST_ACTIONS, MAX_POST_LINKS};
use mostik_plugin_api::{ChatView, Clock, Effect, draft_problem, text_problem, unmarked};

use crate::host::Host;
use crate::lang::{either, plural, tr};
use crate::press::stop_button;
use crate::scan::{self, Item};
use crate::store::{self, Index, Status};
use crate::text::{for_draft, snippet};
use crate::time::{DAY, days, when};

/// The key of the list in the plugin's chat.
pub const LIST: &str = "list";
/// How much of a question a line shows.
const SHOWN: usize = 80;

/// What the list shows: the questions of the period in the chats the plugin reads, as the looks left them.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub days: u64,
    /// The user's clock, by which a question's time is told.
    pub clock: Clock,
    pub titles: BTreeMap<String, String>,
    pub items: Vec<Item>,
    /// The chats it reads, and those looked at back to the period's start (or with nothing written in it).
    pub chats: usize,
    pub covered: usize,
}

impl View {
    /// Whether some chats are still to be looked at for the period.
    pub fn looking(&self) -> bool {
        self.covered < self.chats
    }
}

/// The list as the looks left it, with no request.
pub fn view(host: &mut impl Host) -> Result<View, String> {
    let days = scan::chosen_days(host);
    let mut clock = host.clock();
    // From an older Mostik that tells no time, "now" is the newest message seen.
    clock.ts = clock.ts.max(store::now(host));
    let start = clock.ts.saturating_sub(days * DAY);
    let index = Index::load(host);
    let chats: Vec<ChatView> = host
        .chats()?
        .into_iter()
        .filter(|c| c.read && !scan::notes(c))
        .collect();
    let mut view = View {
        days,
        clock,
        chats: chats.len(),
        ..View::default()
    };
    for c in &chats {
        view.titles.insert(c.id.clone(), c.title.clone());
        let entry = index.chats.get(&c.id);
        let quiet = c.last.is_some_and(|at| at < start) && entry.is_none_or(|e| e.open.is_empty());
        let read = entry.is_some_and(|e| e.covers(start)) && !index.deeper.contains(&c.id);
        view.covered += usize::from(quiet || read);
        for o in entry.map(|e| e.open.as_slice()).unwrap_or_default() {
            if o.marked || o.ts >= start {
                view.items.push(Item {
                    chat: c.id.clone(),
                    open: o.clone(),
                    checked: entry.map(|e| e.at),
                    seen: false,
                });
            }
        }
    }
    Ok(view)
}

/// The list of `view`, in place of the one in the plugin's chat (or at its end, when there is none).
pub fn post(view: &View) -> Effect {
    Effect::Post {
        key: Some(LIST.into()),
        text: list(view),
    }
}

/// The list as the looks left it, in place.
pub fn live(host: &mut impl Host) -> Result<Effect, String> {
    Ok(post(&view(host)?))
}

/// The list of `view` moved to the end of the chat, below what was just written there.
pub fn moved(view: &View) -> [Effect; 2] {
    [Effect::Unpost { key: LIST.into() }, post(view)]
}

/// `Без ответа за 7 дней: 3` and those waiting, the oldest first; then those maybe answered; and, while some
/// chats are still to be looked at, how many were.
fn list(view: &View) -> String {
    let mut items: Vec<&Item> = view.items.iter().collect();
    items.sort_by_key(|i| (i.open.status == Status::Maybe, i.open.ts));
    let (maybe, waiting): (Vec<&Item>, Vec<&Item>) = items.into_iter().partition(|i| i.open.status == Status::Maybe);
    let mut lines = vec![Line::of(match (waiting.is_empty(), view.looking()) {
        (false, _) => tr!(
            "Без ответа за {}: {}",
            "Without an answer in {}: {}",
            days(view.days),
            waiting.len()
        ),
        (true, false) => tr!(
            "Вопросов без ответа за {} нет.",
            "No question without an answer in {}.",
            days(view.days)
        ),
        (true, true) => either(
            "Пока вопросов без ответа не нашёл.",
            "No question without an answer found yet.",
        )
        .into(),
    })];
    let mut taken = (0, 0);
    lines.extend(lines_of(view, &waiting, &mut taken));
    if !maybe.is_empty() {
        lines.push(Line::of(tr!(
            "Возможно, уже ответили: {}",
            "Maybe answered already: {}",
            maybe.len()
        )));
        lines.extend(lines_of(view, &maybe, &mut taken));
    }
    if view.looking() {
        lines.push(Line::of(tr!(
            "Просматриваю чаты: {} из {}, список дополнится сам.",
            "Looking through the chats: {} of {}, the list fills in by itself.",
            view.covered,
            view.chats
        )));
    }
    fit(lines)
}

/// The lines of `items`, each with its link and button while the message may have more (`taken` so far).
fn lines_of(view: &View, items: &[&Item], (links, buttons): &mut (usize, usize)) -> Vec<Line> {
    let mut out = Vec::new();
    for i in items {
        let link = (*links < MAX_POST_LINKS).then(|| link(&i.chat, i.open.ts, i.open.thread));
        *links += usize::from(link.is_some());
        let stop = (*buttons < MAX_POST_ACTIONS)
            .then(|| stop_button(&i.chat, i.open.ts))
            .flatten();
        *buttons += usize::from(stop.is_some());
        let after = [link, stop].into_iter().flatten().collect::<Vec<_>>().join(" ");
        out.push(Line {
            text: line(view, i, &after),
            plain: Some(plain(view, i, &after)),
        });
    }
    out
}

/// A line of the list, and a plainer one where the line would make Mostik refuse the message.
struct Line {
    text: String,
    plain: Option<String>,
}

impl Line {
    fn of(text: String) -> Self {
        Self { text, plain: None }
    }
}

/// `• dev · в треде, вчера 14:20: «Кто владелец?» 👍2 · в треде 2 ответа`, then `after` (its link and button).
fn line(view: &View, item: &Item, after: &str) -> String {
    let o = &item.open;
    let mut place = title(view, &item.chat);
    if o.thread.is_some() {
        place += either(" · в треде", " · in a thread");
    }
    if let Some(from) = &o.from {
        place += &tr!(" · жду от: {}", " · from: {}", safe(&snippet(from, 40), "…"));
    }
    let mut out = format!("• {place}, {}: «{}»", when(view.clock, o.ts), shown_text(&o.text));
    if !o.reactions.is_empty() && draft_problem(&o.reactions).is_none() {
        out = format!("{out} {}", o.reactions);
    }
    if o.status == Status::Unread {
        out += &tr!(
            " · в треде {}",
            " · {} in its thread",
            plural(o.replies as usize, ["ответ", "ответа", "ответов"], ["reply", "replies"])
        );
    }
    with(out, after)
}

/// `• вчера 14:20: (текст не показан)` and `after`: what the user wrote and the titles left out.
fn plain(view: &View, item: &Item, after: &str) -> String {
    let out = format!(
        "• {}: {}",
        when(view.clock, item.open.ts),
        either("(текст не показан)", "(text not shown)")
    );
    with(out, after)
}

fn with(line: String, after: &str) -> String {
    match after.is_empty() {
        true => line,
        false => format!("{line} {after}"),
    }
}

/// Mostik's mark of a link to message `ts` of `chat`, a reply in the thread under `thread`.
pub fn link(chat: &str, ts: u64, thread: Option<u64>) -> String {
    match thread.filter(|t| *t != ts) {
        Some(thread) => format!("{{link:{chat}:{ts}:{thread}}}"),
        None => format!("{{link:{chat}:{ts}}}"),
    }
}

fn title(view: &View, chat: &str) -> String {
    let title = view.titles.get(chat).map_or("", String::as_str);
    safe(&snippet(title, 40), either("чат", "a chat"))
}

/// A message's text as the chat may show it, or a word in its place.
pub fn shown_text(text: &str) -> String {
    for_draft(text, SHOWN).unwrap_or_else(|| either("(текст не показан)", "(text not shown)").into())
}

/// `s`, or `instead` when Mostik would refuse it.
fn safe(s: &str, instead: &str) -> String {
    match s.trim().is_empty() || draft_problem(s).is_some() {
        true => instead.into(),
        false => unmarked(s),
    }
}

/// The lines Mostik takes in one message, each as it is or plainer, and how many more there are where they end.
/// A line it would refuse even plain is left out.
fn fit(lines: Vec<Line>) -> String {
    let mut out = String::new();
    let total = lines.len();
    for (i, line) in lines.into_iter().enumerate() {
        let rest = tr!("… и ещё строк: {}", "… and {} more lines", total - i);
        let room = MAX_POST - rest.chars().count() - 1;
        // The plainer line only in place of one Mostik would refuse.
        for text in [Some(line.text), line.plain].into_iter().flatten() {
            match added(&out, &text, room) {
                Added::Refused => continue,
                Added::Long => return format!("{out}\n{rest}"),
                Added::Taken(next) => {
                    out = next;
                    break;
                }
            }
        }
    }
    out
}

/// A message of `head` and those of `lines` Mostik would take with it, and how many those are.
pub fn joined(head: String, lines: impl Iterator<Item = String>) -> (String, usize) {
    /// Room left for a line after them.
    const AFTER: usize = 100;
    let mut out = head;
    let mut shown = 0;
    for line in lines {
        if let Added::Taken(next) = added(&out, &line, MAX_POST - AFTER) {
            out = next;
            shown += 1;
        }
    }
    (out, shown)
}

enum Added {
    Taken(String),
    /// Past `room`.
    Long,
    /// Within it, but Mostik would refuse the message.
    Refused,
}

/// `out` and `line` on a line of its own, when that is at most `room` characters Mostik takes.
fn added(out: &str, line: &str, room: usize) -> Added {
    let next = match out.is_empty() {
        true => line.to_owned(),
        false => format!("{out}\n{line}"),
    };
    if next.chars().count() > room {
        Added::Long
    } else if text_problem(&next, true).is_some() {
        Added::Refused
    } else {
        Added::Taken(next)
    }
}

#[cfg(test)]
mod tests;
