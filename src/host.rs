//! What the plugin asks of Mostik, behind a trait so that tests can answer instead.

use std::collections::BTreeMap;

use mostik_plugin_api::guest::{self, Found, Page};
use mostik_plugin_api::{ChatView, Clock, HostCall, HostReply, PostView};

pub trait Host {
    fn chats(&mut self) -> Result<Vec<ChatView>, String>;
    /// The newest messages of a chat, older than `before` when given; thread replies are not among them.
    fn history(&mut self, chat: &str, before: Option<u64>) -> Result<Page, String>;
    /// The first messages of a chat after `after`.
    fn after(&mut self, chat: &str, after: u64) -> Result<Page, String>;
    /// The newest replies of the thread under message `thread`.
    fn thread(&mut self, chat: &str, thread: u64) -> Result<Page, String>;
    fn search(&mut self, chat: &str, query: &str) -> Result<Found, String>;
    fn get(&mut self, key: &str) -> Option<String>;
    fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), String>;
    /// The keys of its storage: none when Mostik does not tell them.
    fn keys(&mut self) -> Vec<String>;
    fn settings(&mut self) -> BTreeMap<String, bool>;
    /// The values of its choices.
    fn choices(&mut self) -> BTreeMap<String, String>;
    /// The time of the call: `ts` 0 from a Mostik that gives none.
    fn clock(&mut self) -> Clock;
    /// Message `n` of its own chat, when it is there.
    fn own_post(&mut self, n: u64) -> Option<PostView>;
}

/// A page: Mostik gives at most this many messages a request.
pub const PAGE: u16 = 50;

pub struct Mostik;

impl Host for Mostik {
    fn chats(&mut self) -> Result<Vec<ChatView>, String> {
        guest::chats()
    }

    fn history(&mut self, chat: &str, before: Option<u64>) -> Result<Page, String> {
        guest::history_page(chat, before, PAGE)
    }

    fn after(&mut self, chat: &str, after: u64) -> Result<Page, String> {
        guest::after_page(chat, after, PAGE)
    }

    fn thread(&mut self, chat: &str, thread: u64) -> Result<Page, String> {
        guest::thread_page(chat, thread, None, PAGE)
    }

    fn search(&mut self, chat: &str, query: &str) -> Result<Found, String> {
        guest::search(&[chat.to_owned()], query, 20)
    }

    fn get(&mut self, key: &str) -> Option<String> {
        guest::storage_get(key).ok().flatten()
    }

    fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), String> {
        guest::storage_set(key, value)
    }

    fn keys(&mut self) -> Vec<String> {
        match guest::call(&HostCall::StorageKeys) {
            HostReply::Keys { keys } => keys,
            _ => vec![],
        }
    }

    fn settings(&mut self) -> BTreeMap<String, bool> {
        guest::settings().unwrap_or_default()
    }

    fn choices(&mut self) -> BTreeMap<String, String> {
        guest::choices().unwrap_or_default()
    }

    fn clock(&mut self) -> Clock {
        guest::now()
    }

    fn own_post(&mut self, n: u64) -> Option<PostView> {
        let (posts, _) = guest::own_chat(Some(n.saturating_add(1)), 1).ok()?;
        posts.into_iter().find(|p| p.n == n)
    }
}
