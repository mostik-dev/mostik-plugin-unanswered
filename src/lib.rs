//! «Кто мне не ответил», «Who hasn't answered me»: the user's questions in Telemost chats that nobody
//! answered, found without AI.
//!
//! A stub: the plugin has no commands yet.

use mostik_plugin_api::Manifest;
use mostik_plugin_api::guest::{Plugin, export_plugin};

struct Unanswered;

impl Plugin for Unanswered {
    fn manifest() -> Manifest {
        Manifest {
            id: "chats.unanswered".into(),
            name: "Who hasn't answered me".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Your questions in chats that nobody answered.".into(),
            ..Manifest::default()
        }
    }
}

export_plugin!(Unanswered);
