//! What the plugin keeps between calls. A key a chat holds what the user said of its messages
//! (marked, dismissed) and the threads found answered; one key, the index, holds what each chat's last
//! check left open, so that a call that reads a few chats tells of all of them. Texts are kept cut short;
//! Mostik removes it all on sign-out.

use std::collections::{BTreeMap, BTreeSet};

use mostik_plugin_api::limits::MAX_STORAGE_VALUE;
use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::time::{DAY, MAX_DAYS};

const NOW: &str = "now";
const INDEX: &str = "index";
const REMINDED: &str = "reminded";
const CHAT: &str = "chat:";
/// The most chats no longer granted forgotten in one run: each is a call to Mostik.
const FORGET: usize = 5;

/// Marks a chat keeps; the oldest go first.
pub const MAX_MARKED: usize = 20;
const MAX_KEPT: usize = 200;
/// A dismissal or an answered thread is kept past the longest period by this much.
const KEPT_FOR: u64 = (MAX_DAYS + 15) * DAY;
/// Room left under Mostik's limit of a value.
const MAX_VALUE: usize = MAX_STORAGE_VALUE - 1024;
/// How much of a message's text is kept, and of one reminded of.
pub const KEPT_TEXT: usize = 100;
pub const REMIND_TEXT: usize = 60;
/// How many questions reminded of are kept: past it, one is reminded of again before a day passes.
const MAX_REMINDED: usize = 500;

/// A message the user waits for an answer to, marked by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub ts: u64,
    /// The message its thread is under, for a reply in a thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    pub author: String,
    /// The user wrote it: then anyone else's reply answers it, else only its author's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mine: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatState {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marked: Vec<Marked>,
    /// Times of questions found by their words that the user stopped waiting for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed: Vec<u64>,
    /// Times of the user's questions whose threads someone else answered: not read again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<u64>,
}

impl ChatState {
    pub fn load(host: &mut impl Host, chat: &str) -> Self {
        host.get(&chat_key(chat))
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    /// Writes it back without what is too old, dropping the oldest until it fits; an empty one is removed.
    pub fn save(mut self, host: &mut impl Host, chat: &str, now: u64) -> Result<(), String> {
        for list in [&mut self.dismissed, &mut self.answered] {
            list.sort_unstable();
            list.dedup();
            list.retain(|ts| now.saturating_sub(*ts) <= KEPT_FOR);
            cut_oldest(list, MAX_KEPT);
        }
        self.marked.sort_by_key(|m| m.ts);
        self.marked.dedup_by_key(|m| m.ts);
        cut_oldest(&mut self.marked, MAX_MARKED);
        loop {
            if self == ChatState::default() {
                return host.set(&chat_key(chat), None);
            }
            let value = serde_json::to_string(&self).map_err(|e| e.to_string())?;
            if value.len() <= MAX_VALUE {
                return host.set(&chat_key(chat), Some(&value));
            }
            if !self.answered.is_empty() {
                self.answered.remove(0);
            } else if !self.dismissed.is_empty() {
                self.dismissed.remove(0);
            } else {
                self.marked.remove(0);
            }
        }
    }

    pub fn marked_at(&self, ts: u64) -> Option<&Marked> {
        self.marked.iter().find(|m| m.ts == ts)
    }
}

fn chat_key(chat: &str) -> String {
    format!("{CHAT}{chat}")
}

fn cut_oldest<T>(list: &mut Vec<T>, max: usize) {
    if list.len() > max {
        list.drain(..list.len() - max);
    }
}

fn is_false(b: &bool) -> bool {
    !b
}

fn is_zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}

/// A question or mark a check left open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open {
    pub ts: u64,
    /// The message its thread is under, for a reply in a thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    pub text: String,
    pub status: Status,
    /// Marked by hand.
    #[serde(default, skip_serializing_if = "is_false")]
    pub marked: bool,
    /// Of a message someone else wrote: its author, whose answer is waited for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Replies in its thread.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub replies: u32,
    /// Its reactions as shown: `👍2 👀`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reactions: String,
    /// When a check last read its thread: the thread least lately read is read first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thread_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing after it reads as an answer.
    Waiting,
    /// Only reactions.
    Reacted,
    /// Its thread has replies not read.
    Unread,
    /// Someone wrote soon after it: maybe about it.
    Maybe,
}

/// A chat's last check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// When, by [`now`].
    pub at: u64,
    /// The time of the newest message of the chat it read: one Mostik tells newer
    /// ([`ChatView::last`](mostik_plugin_api::ChatView::last)) has something new.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub newest: u64,
    /// When, by the user's clock ([`Host::clock`]): `at` may run ahead of it with a message's time.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub read_at: u64,
    /// The start of the period it was read for, by message time, or of a longer one read before when the two
    /// met: a longer period reads it again. None of one kept before this was told (see [`Entry::covers`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub since: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<Open>,
}

impl Entry {
    /// Whether it was read for a period that goes back to `since`. Its pages may have ended short of that in a
    /// busy chat: what they did not reach is read later, that chat alone ([`Index::deeper`]).
    pub fn covers(&self, since: u64) -> bool {
        self.since != 0 && self.since <= since
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    #[serde(default)]
    pub chats: BTreeMap<String, Entry>,
    /// The version of the words ([`CUES`]) its questions were found by: none of one kept before there were
    /// versions.
    #[serde(default)]
    pub cues: u32,
    /// Busy chats whose first page did not go back to the period's start: each is read deeper, alone, by a look
    /// of its own, the first first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deeper: Vec<String>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            chats: BTreeMap::new(),
            cues: CUES,
            deeper: Vec::new(),
        }
    }
}

/// The version of the words that tell a question (`cues`): 1 from when «пришли» asks only where a clause begins.
const CUES: u32 = 1;

impl Index {
    pub fn load(host: &mut impl Host) -> Self {
        let mut index: Self = host
            .get(INDEX)
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        index.recheck();
        index
    }

    /// What was found by older words and is no question by these goes, at once: not only once its chat is
    /// read again. Only what was kept whole: of one cut short the end may be the question. Marked ones stay.
    fn recheck(&mut self) {
        if self.cues >= CUES {
            return;
        }
        for e in self.chats.values_mut() {
            e.open.retain(|o| {
                o.marked || o.text.ends_with('…') || crate::cues::question(&o.text) || crate::cues::request(&o.text)
            });
        }
        self.cues = CUES;
    }

    /// Writes it back, with only the chats of `keep` when given, dropping the oldest of what was found open
    /// until it fits.
    pub fn save(mut self, host: &mut impl Host, keep: Option<&BTreeSet<&str>>) -> Result<(), String> {
        if let Some(keep) = keep {
            self.chats.retain(|chat, _| keep.contains(chat.as_str()));
            self.deeper.retain(|chat| keep.contains(chat.as_str()));
        }
        loop {
            let value = serde_json::to_string(&self).map_err(|e| e.to_string())?;
            if value.len() <= MAX_VALUE {
                return host.set(INDEX, Some(&value));
            }
            let mut all: Vec<(u64, String)> = self
                .chats
                .iter()
                .flat_map(|(chat, e)| e.open.iter().map(move |o| (o.ts, chat.clone())))
                .collect();
            all.sort_unstable();
            // As many of the oldest as the excess is long, about: one at a time would write it over and over.
            let each = value.len() / all.len().max(1);
            let over = (value.len() - MAX_VALUE).div_ceil(each.max(1)).max(1);
            match all.is_empty() {
                false => {
                    for (ts, chat) in all.into_iter().take(over) {
                        if let Some(e) = self.chats.get_mut(&chat) {
                            e.open.retain(|o| o.ts != ts);
                        }
                    }
                }
                // Then the chats checked longest ago: they are checked first anyway.
                true => {
                    let Some(chat) = self.chats.iter().min_by_key(|(_, e)| e.at).map(|(c, _)| c.clone()) else {
                        return host.set(INDEX, None);
                    };
                    self.chats.remove(&chat);
                }
            }
        }
    }
}

/// Now: the time of the call, or the newest message time seen so far where Mostik gives none.
pub fn now(host: &mut impl Host) -> u64 {
    let seen = host.get(NOW).and_then(|v| v.parse().ok()).unwrap_or(0);
    seen.max(host.clock().ts)
}

/// The questions reminded of, by [`asked`]: when last, and what they were.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminded(pub BTreeMap<String, Remind>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remind {
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    pub text: String,
}

/// What a question is known by: its chat and time.
pub fn asked(chat: &str, ts: u64) -> String {
    format!("{chat} {ts}")
}

impl Reminded {
    /// What is kept, without what was last reminded of past the longest period before `now`.
    pub fn load(host: &mut impl Host, now: u64) -> Self {
        let mut out: Self = host
            .get(REMINDED)
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        out.0.retain(|_, r| now.saturating_sub(r.at) <= KEPT_FOR);
        out
    }

    /// Its size written.
    pub fn size(&self) -> usize {
        serde_json::to_string(self).map_or(0, |s| s.len())
    }

    /// Keeps `r` as `key`, unless a new one would not fit where it is kept: so that saving never drops one
    /// reminded of lately, and so reminded of again too soon. `size` is its size written ([`Self::size`]),
    /// kept up to date.
    pub fn add(&mut self, size: &mut usize, key: String, r: Remind) -> bool {
        // Kept as it was first, but for when: its size does not change.
        if let Some(old) = self.0.get_mut(&key) {
            old.at = r.at;
            return true;
        }
        let more = serde_json::to_string(&(&key, &r)).map_or(usize::MAX, |s| s.len());
        if self.0.len() >= MAX_REMINDED || size.saturating_add(more) > MAX_VALUE {
            return false;
        }
        *size += more;
        self.0.insert(key, r);
        true
    }

    /// Writes it back, the oldest going first should it not fit.
    pub fn save(mut self, host: &mut impl Host) -> Result<(), String> {
        loop {
            if self.0.is_empty() {
                return host.set(REMINDED, None);
            }
            let value = serde_json::to_string(&self).map_err(|e| e.to_string())?;
            if value.len() <= MAX_VALUE && self.0.len() <= MAX_REMINDED {
                return host.set(REMINDED, Some(&value));
            }
            let oldest = self.0.iter().min_by_key(|(_, r)| r.at).map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.0.remove(&k);
            }
        }
    }
}

/// Forgets what it kept of chats no longer granted, at most [`FORGET`] of them a run.
pub fn forget_gone(host: &mut impl Host, keep: &BTreeSet<&str>) {
    let gone: Vec<String> = host
        .keys()
        .into_iter()
        .filter(|k| k.strip_prefix(CHAT).is_some_and(|chat| !keep.contains(chat)))
        .take(FORGET)
        .collect();
    for key in gone {
        let _ = host.set(&key, None);
    }
}

pub fn save_now(host: &mut impl Host, now: u64) -> Result<(), String> {
    host.set(NOW, Some(&now.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    #[test]
    fn a_reminder_without_room_waits_and_none_kept_is_dropped() {
        let mut host = Fake::default();
        let now = 100 * DAY;
        let mut reminded = Reminded::load(&mut host, now);
        let mut size = reminded.size();
        let remind = |at| Remind {
            at,
            thread: None,
            text: "я".repeat(REMIND_TEXT),
        };
        let mut n = 0;
        while reminded.add(&mut size, asked(&format!("chat-{:032}", n % 11), n), remind(now)) {
            n += 1;
        }
        assert!(n > 100 && reminded.0.len() as u64 == n);
        // Counted a little over, never under: saving finds it fits.
        assert!(size >= reminded.size() && reminded.size() <= MAX_VALUE);
        // One kept already is told again in its place, its text as it was first: its size does not grow.
        let first = asked("chat-00000000000000000000000000000000", 0);
        let longer = Remind {
            text: "я".repeat(3 * REMIND_TEXT),
            ..remind(now + DAY)
        };
        assert!(reminded.add(&mut size, first.clone(), longer));
        assert_eq!(reminded.0[&first], remind(now + DAY));
        assert!(size >= reminded.size() && reminded.size() <= MAX_VALUE);
        reminded.save(&mut host).unwrap();
        assert_eq!(Reminded::load(&mut host, now).0.len() as u64, n);
        // Past the longest period they go.
        assert!(Reminded::load(&mut host, now + KEPT_FOR + 1).0.len() == 1);
    }

    #[test]
    fn chats_no_longer_granted_are_forgotten_a_few_a_run() {
        let mut host = Fake::default();
        for c in 0..8 {
            host.set(&chat_key(&format!("c{c}")), Some("{}")).unwrap();
        }
        host.set(INDEX, Some("{}")).unwrap();
        let keep = BTreeSet::from(["c0"]);
        forget_gone(&mut host, &keep);
        assert_eq!(host.storage.len(), 1 + 1 + 7 - FORGET);
        forget_gone(&mut host, &keep);
        let left: Vec<&str> = host.storage.keys().map(String::as_str).collect();
        assert_eq!(left, ["chat:c0", INDEX]);
    }

    fn marked(ts: u64) -> Marked {
        Marked {
            ts,
            thread: None,
            author: "Я".into(),
            mine: true,
            text: "Кто владелец?".into(),
        }
    }

    fn open(ts: u64) -> Open {
        Open {
            ts,
            thread: Some(1),
            text: "я".repeat(KEPT_TEXT),
            status: Status::Reacted,
            marked: false,
            from: None,
            replies: 2,
            reactions: "👍2".into(),
            thread_at: 0,
        }
    }

    #[test]
    fn a_chat_state_goes_and_comes_back() {
        let mut host = Fake::default();
        let state = ChatState {
            marked: vec![marked(5 * DAY)],
            dismissed: vec![4 * DAY],
            answered: vec![3 * DAY],
        };
        state.clone().save(&mut host, "c1", 6 * DAY).unwrap();
        assert_eq!(ChatState::load(&mut host, "c1"), state);
        assert_eq!(ChatState::load(&mut host, "c2"), ChatState::default());
        ChatState::default().save(&mut host, "c1", 6 * DAY).unwrap();
        assert!(host.storage.is_empty());
    }

    #[test]
    fn old_dismissals_and_extra_marks_go() {
        let mut host = Fake::default();
        let now = 100 * DAY;
        let state = ChatState {
            marked: (0..30).map(|i| marked(now - i * DAY)).collect(),
            dismissed: vec![now - 50 * DAY, now - DAY, now - DAY],
            answered: vec![now - 60 * DAY, now - 2 * DAY],
        };
        state.save(&mut host, "c1", now).unwrap();
        let back = ChatState::load(&mut host, "c1");
        assert_eq!(back.dismissed, [now - DAY]);
        assert_eq!(back.answered, [now - 2 * DAY]);
        assert_eq!(back.marked.len(), MAX_MARKED);
        assert_eq!(back.marked[0].ts, now - 19 * DAY);
    }

    #[test]
    fn what_older_words_took_for_a_question_goes_at_once() {
        let mut host = Fake::default();
        let with = |ts: u64, text: &str, marked: bool| Open {
            text: text.into(),
            marked,
            thread: None,
            ..open(ts)
        };
        let kept = [
            with(1, "Деньги пришли. Еще раз спасибо", false),
            with(2, "Кто владелец таблицы?", false),
            with(3, "Пришли отчёт", false),
            with(4, "Деньги пришли", true),
            with(5, &format!("{}…", "я".repeat(KEPT_TEXT)), false),
        ];
        // As an index of an older version was written: without the version of its words.
        let old = serde_json::json!({"chats": {"c1": {"at": 5, "open": kept}}});
        host.storage.insert(INDEX.into(), old.to_string());
        let index = Index::load(&mut host);
        let left: Vec<u64> = index.chats["c1"].open.iter().map(|o| o.ts).collect();
        assert_eq!(left, [2, 3, 4, 5]);
        assert_eq!(index.cues, CUES);
        // Written so, it is not looked at again.
        index.save(&mut host, None).unwrap();
        assert!(host.storage[INDEX].contains(&format!("\"cues\":{CUES}")));
    }

    #[test]
    fn the_index_keeps_granted_chats_and_fits() {
        let mut host = Fake::default();
        let mut index = Index::default();
        index.chats.insert(
            "c1".into(),
            Entry {
                at: 5,
                open: (0..2000).map(open).collect(),
                ..Entry::default()
            },
        );
        index.chats.insert(
            "gone".into(),
            Entry {
                at: 1,
                open: vec![open(7)],
                ..Entry::default()
            },
        );
        index.save(&mut host, Some(&BTreeSet::from(["c1"]))).unwrap();
        assert!(host.storage["index"].len() <= MAX_VALUE);
        let back = Index::load(&mut host);
        assert_eq!(back.chats.keys().collect::<Vec<_>>(), ["c1"]);
        let kept = &back.chats["c1"].open;
        // The newest stay.
        assert!(kept.len() < 2000 && kept.last().unwrap().ts == 1999);
        assert_eq!(kept[0], open(2000 - kept.len() as u64));
    }
}
