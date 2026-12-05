# mostik-plugin-unanswered
Плагин Мостика: ваши вопросы без ответа в чатах Телемоста / Mostik plugin: your unanswered questions in Telemost chats

Пока заготовка: у плагина нет команд. Тексты на русском или английском, как интерфейс Мостика.

## Установка

1. Скачайте из [Releases](../../releases) в одну папку `mostik_plugin_unanswered.wasm` и его подпись
   `mostik_plugin_unanswered.wasm.minisig`: без подписи Мостик модуль не установит.
2. В настройках Мостика откройте «Плагины» и нажмите «Установить плагин…».

## Сборка

```bash
rustup target add wasm32-unknown-unknown
cargo test
cargo build --release --target wasm32-unknown-unknown
# target/wasm32-unknown-unknown/release/mostik_plugin_unanswered.wasm
```

Модуль называет ключ издателя из `minisign.pub`, поэтому Мостик ставит его только с подписью этим ключом. Её делает
CI из секрета организации `MINISIGN_KEY`. Своя сборка без ключа ставится, только если убрать `publisher` в
`src/lib.rs`, и подписанный плагин она не заменит.

CI проверяет формат, clippy и тесты и собирает модуль на каждый push в `dev` и `main` и на pull request (артефакт
`mostik-plugin-unanswered-X.Y.Z`). Push в `main` публикует модуль в Releases с тегом `vX.Y.Z`, подписанный и
аттестованный: X.Y берётся из `Cargo.toml`, Z на единицу больше последнего релиза `vX.Y.*`. Для новой функции поднимите
X.Y в `Cargo.toml`. Версию релиза CI ставит только в сборку: чтобы пересобрать `vX.Y.Z` точно, возьмите коммит тега и
сначала поставьте `X.Y.Z` в `Cargo.toml`.
