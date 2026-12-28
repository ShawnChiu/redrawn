# Contributing a Translation

Translations live in this directory as TOML files named after their BCP 47 language tag (for example, `en.toml`, `zh-TW.toml`, `ja.toml`, `de.toml`, `zh-CN.toml`). Adding a new language requires no Rust code changes.

## Steps

1. **Copy the English template**
   Copy `en.toml` to `<bcp47-code>.toml` (e.g. `ja.toml`, `de.toml`, `zh-CN.toml`).

2. **Update `[meta]`**
   - `name`: The language name written in its own language (shown in the Language picker, e.g. `"日本語"`, `"Deutsch"`, `"简体中文"`).
   - `match`: One or more BCP 47 prefixes matched against the user's Windows UI language when **System default** is selected (e.g. `["ja"]`, `["de"]`, `["zh-CN", "zh-SG", "zh-Hans"]`).

3. **Translate `[tray]` and `[panel]`**
   - Partial translations are welcome: any missing key automatically falls back to `en.toml`.
   - Keep `{placeholder}` names exactly as written (do not translate the words inside braces). You may reorder placeholders to fit natural grammar.
   - For `many_programs` and `now_many`, two count placeholders are available so your language can phrase lists naturally:
     - `{total}` — the total number of items (e.g. `"套用中：{first} 等 {total} 個視窗"`).
     - `{rest}` — the remaining count (`total - 1`, e.g. `"Active: {first} and {rest} more"`).

4. **Validate your file**
   Run the locale tests to verify TOML syntax, keys, and placeholders (`redrawn-gui` requires Rust 1.100+):

   ```sh
   cargo test -p redrawn-gui -- words
   cargo test -p redrawn-config -- language
   ```
