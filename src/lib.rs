//! «Кто мне не ответил»: the user's questions in Telemost chats that nobody answered. The plugin's own chat in
//! Mostik has one list of them, with how long they wait, that keeps itself up to date: while Mostik is open the
//! plugin looks at the chats every few minutes, finds questions by signs and words and answers by their place,
//! and changes the list in place. It reminds of those waiting over 4 hours, or as long as the user picked, in the
//! working day, and tells of those answered. A message's menu marks one by hand or dismisses one, and so does the
//! button by it in the list. No AI, nothing sent: the plugin reads the user's chats and keeps short notes of them
//! in its own storage.

mod actions;
mod cues;
#[cfg(test)]
mod fake;
mod host;
mod lang;
mod manifest;
mod press;
mod remind;
mod report;
mod scan;
mod store;
mod text;
mod time;

use mostik_plugin_api::guest::{Plugin, export_plugin};
use mostik_plugin_api::{ChatView, Clock, Effect, Manifest, MessageView};

use host::Mostik;

struct Unanswered;

impl Plugin for Unanswered {
    fn manifest() -> Manifest {
        manifest::manifest()
    }

    fn message_action(action: &str, chat: &ChatView, message: &MessageView) -> Result<Vec<Effect>, String> {
        actions::act(&mut Mostik, action, chat, message)
    }

    fn press(n: u64, action: &str, _now: Clock) -> Result<Vec<Effect>, String> {
        press::press(&mut Mostik, n, action)
    }

    fn hello(_now: Clock) -> Result<Vec<Effect>, String> {
        press::hello(&mut Mostik)
    }

    fn wake(tag: &str, _due: u64, _now: Clock) -> Result<Vec<Effect>, String> {
        remind::wake(&mut Mostik, tag)
    }
}

export_plugin!(Unanswered);
