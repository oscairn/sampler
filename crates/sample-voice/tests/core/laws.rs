// SPDX-License-Identifier: AGPL-3.0-or-later
//! The laws, against the fork's documented values.
use oscairn_sample_voice::{boxes, laws, measured};

#[test]
fn law_values() {
    assert!(
        boxes::source(80) == 642.0
            && boxes::source(96) == 772.0
            && boxes::source(127) == 1024.0
            && boxes::source(64) == 512.0
    );
    near!(20.0 * f64::from(laws::filter_gain(230)).log10(), -5.45, 1e-4); // K21: the default gain
    near!(laws::level_gain(127), 1.0, 1e-7);
    near!(
        20.0 * f64::from(laws::level_gain(64)).log10(),
        -0.375 * (40.0 * (127.0f64 / 64.0).log10() / 0.375).round(),
        1e-5
    );
    near!(laws::attack_seconds(30), 0.00435516, 1e-7);
    near!(laws::release_seconds_per_60db(127), 105.719, 1e-3); // the fork 0.8.4: equal to 126, as measured
    near!(laws::filter_damping(16), 1.0, 1e-6);
    near!(laws::damping_limit(440.0 * (4812.0f64 / 1200.0).exp2()), 1.0016, 1e-3);
    near!(laws::cutoff_cents(244.0), -2909.5, 0.5); // between the measured knots 240 and 256
    near!(laws::cutoff_cents(8.0), -5772.0, 0.5); // the bottom of the range, measured (no extrapolation)
    near!(laws::cutoff_cents(300.0), -2416.0, 0.5); // the fork's knots from 264 on (K20)
    near!(measured::filter_release_factor(86), 0.9525, 1e-6); // the filter envelope's release, measured
    near!(measured::filter_release_factor(88), 1.0, 1e-6);
    near!(measured::filter_release_factor(92), 0.973, 1e-6);
    let flat = laws::Velocity { sensitivity: 0, offset: 0, curve: 3 };
    near!(flat.gain(laws::scale_2048(1)), 1.0, 1e-7); // sensitivity 0: every velocity at full level
    near!(laws::filter_depth_velocity_factor(39, 2, 100), 1.0 + 39.0 / 64.0 * (0.854 + 0.131 * 4.0 / 16.0 - 1.0), 1e-6);
}
