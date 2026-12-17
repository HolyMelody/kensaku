# Third-party notices (Sampan additions)

Upstream kensaku ships its own third-party components (see `src-tauri/Cargo.toml`,
`src-tauri/Cargo.lock` and `src-tauri/vendor/`). This fork adds the items
below; they are not part of upstream.

## OpenCC character-variant tables (Apache-2.0)

- Source: <https://github.com/BYVoid/OpenCC> — data files `data/dictionary/STCharacters.txt`
  and `data/dictionary/TSCharacters.txt` (OpenCC is distributed under the Apache
  License, Version 2.0: <http://www.apache.org/licenses/LICENSE-2.0>).
- Derived file: `src-tauri/src/query/data/han_variants.tsv`.
- Derivation: both dictionaries were filtered to single-character keys that map
  to exactly one single-character value, merged in both directions, de-duplicated
  and sorted. The table header repeats the source and license. No OpenCC code is
  linked; only this derived mapping is embedded in the binary.

## `pinyin` crate 0.11.0 (MIT)

- Crate: <https://crates.io/crates/pinyin> — repository
  <https://github.com/mozillazg/rust-pinyin>, MIT License.
- Used by `src-tauri/src/search/pinyin.rs` with `default-features = false,
  features = ["plain"]` (zero transitive dependencies); provides the
  `to_pinyin()` scalar lookup, `Pinyin::plain()` and `Pinyin::first_letter()`.

## `embed-resource` crate 3.0.12（build-time only）

- Build dependency of `cli/build.rs`（沿用 `src-tauri` 已有版本）：编译期嵌入
  Common Controls v6 manifest；只参与构建资源编译，不链接进运行时产物，
  不随二进制分发第三方代码。