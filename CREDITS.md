# Credits and source provenance

Oscairn Sampler is under AGPL-3.0-or-later (`LICENSE`). It contains or derives from:

| what | where | licence |
|---|---|---|
| CLAP headers (for the tests) | `third_party/clap` | MIT |
| Oscairn SDK headers (for the tests); its Rust bindings `oscairn-clap-sys` (a cargo dependency) | `third_party/oscairn-clap` | MIT |
| Rust crates: clap-sys, itoa, libm, memchr, serde_core, serde_json, zmij | cargo dependencies (`Cargo.lock`), licences in `tools/release/` | MIT |
| samplepack (Oscairn Sample Pack reader and decoder) | `third_party/samplepack` | MIT |
| The sample-engine fork of sfizz: its measured element laws and envelope tables, and the element voice code the engine re-implements | `crates/sample-voice/src/laws.rs`, `crates/sample-voice/src/tables.rs`; parts of `crates/sample-voice/src/envelope.rs` and `crates/sample-voice/src/filter.rs` | BSD-2-Clause |

Details and upstream sources: `third_party/NOTICES.md` and each `third_party/*/upstream.json`.
Existing copyright and license notices in individual files remain authoritative.
