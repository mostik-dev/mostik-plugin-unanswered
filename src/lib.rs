//! «Кто мне не ответил», «Who hasn't answered me»: the user's questions in Telemost chats that nobody
//! answered, found without AI.
//!
//! A stub: the plugin has no commands yet. Its texts are in the language of Mostik's interface,
//! Russian or English.

mod lang;

use lang::either;
use mostik_plugin_api::Manifest;
use mostik_plugin_api::guest::{Plugin, export_plugin};

struct Unanswered;

impl Plugin for Unanswered {
    fn manifest() -> Manifest {
        Manifest {
            id: "chats.unanswered".into(),
            name: either("Кто мне не ответил", "Who hasn't answered me").into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: either(
                "Ваши вопросы в чатах, на которые никто не ответил.",
                "Your questions in chats that nobody answered.",
            )
            .into(),
            publisher: Some(publisher().into()),
            ..Manifest::default()
        }
    }
}

/// The publisher's key, the second line of `minisign.pub`: Mostik installs the module only with its
/// signature by this key, `mostik_plugin_unanswered.wasm.minisig`, which CI makes for every release.
fn publisher() -> &'static str {
    include_str!("../minisign.pub")
        .lines()
        .nth(1)
        .unwrap_or_default()
        .trim()
}

export_plugin!(Unanswered);

#[cfg(test)]
mod tests {
    use super::*;
    use mostik_plugin_api::Lang;
    use mostik_plugin_api::guest::in_lang;

    #[test]
    fn the_manifest_is_in_each_language() {
        let [ru, en] = Lang::ALL.map(|lang| in_lang(lang, Unanswered::manifest));
        assert_eq!(
            (ru.name.as_str(), en.name.as_str()),
            ("Кто мне не ответил", "Who hasn't answered me")
        );
        assert_ne!(ru.description, en.description);
        // validate() takes the publisher only as a minisign key.
        for m in [&ru, &en] {
            assert!(m.publisher.is_some(), "{}", m.name);
            assert_eq!(m.validate(), Ok(()), "{}", m.name);
        }
        // Mostik refuses a plugin that is another one in another language.
        assert!(ru.same_but_texts(&en) && en.same_but_texts(&ru));
    }
}
