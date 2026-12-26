// SPDX-License-Identifier: AGPL-3.0-or-later
//! The engine against the C++ one it was ported from (0.12.1): random sounds, notes, controllers, parameters, models and
//! streams, each script played by both. `scripts/<n>.f32` is what the C++ engine played (built without fused
//! multiply-adds; every eighth frame) in 1027, 1029, 1030 and 1039. The others are this engine's, the same as the C++
//! one's until it left them on purpose: 1013 for the filter sections at 88.2 kHz, and all eight (1003, 1013, 1015, 1019,
//! 1025, 1033, 1034, 1040) for the decays' measured slopes (`laws::decay_slope`).
mod script;

/// Of a value, or of full scale when it is less. (The C++ engine's own vector and scalar builds differ by up to 7e-6 here.)
const TOLERANCE: f32 = 2e-5;

#[test]
fn plays_as_the_cpp_engine() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/replay/scripts");
    let mut scripts = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "txt") {
            continue;
        }
        let ours = script::play(&std::fs::read_to_string(&path).unwrap());
        let theirs = std::fs::read(path.with_extension("f32")).unwrap();
        let theirs: Vec<f32> = theirs.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        assert_eq!(ours.len(), theirs.len(), "{path:?}");
        let same = |(a, b): (&f32, &f32)| (a - b).abs() <= TOLERANCE * b.abs().max(1.0);
        let differ = ours.iter().zip(&theirs).position(|pair| !same(pair));
        assert_eq!(differ.map(|k| (k, ours[k], theirs[k])), None, "{path:?}: value, ours, theirs");
        scripts += 1;
    }
    assert_eq!(scripts, 12);
}
