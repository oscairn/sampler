# Third-party notices

| what | where | licence | upstream |
|---|---|---|---|
| CLAP headers, for the tests | `third_party/clap` | MIT (`third_party/clap/LICENSE`) | `third_party/clap/upstream.json` |
| Oscairn SDK headers, for the tests; the plugin uses their Rust bindings, `oscairn-clap-sys` (a cargo dependency at a pinned commit) | `third_party/oscairn-clap` | MIT (`third_party/oscairn-clap/LICENSE`) | `third_party/oscairn-clap/upstream.json` |
| The reference's measured element laws and envelope time tables, from the sample-engine fork of sfizz | `crates/sample-voice/src/laws.rs`, `crates/sample-voice/src/tables.rs` (each keeps its BSD notice); the parts of `crates/sample-voice/src/envelope.rs` and `crates/sample-voice/src/filter.rs` re-implementing the fork's element voice code (their headers say which) | BSD-2-Clause (`third_party/sfizz-laws/LICENSE`) | `third_party/sfizz-laws/upstream.json` |
| samplepack: the Oscairn Sample Pack reader and FLAC subset decoder (the shell's sample loader) | `third_party/samplepack` (a submodule at a pinned commit) | MIT (`third_party/samplepack/LICENSE`) | https://github.com/oscairn/samplepack |
| Rust crates built into the plugin: clap-sys, itoa, libm, memchr, serde_core, serde_json, zmij | cargo dependencies, versions in `Cargo.lock` | MIT (`tools/release/<crate>-LICENSE`) | https://crates.io |

Everything else in this repository is the Oscairn project's own, under AGPL-3.0-or-later (`LICENSE`).
