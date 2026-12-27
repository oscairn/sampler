// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a layer's kernel is compiled for.

/// The filter's sections. "Damping 1" sections ignore the resonance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Filter {
    /// Types 9 and 18 (bypass), 21 (flat at the filter's level), and any not built.
    Thru,
    /// Type 0: two low-pass sections.
    LowPass2,
    /// Type 4: a low-pass section and a fixed high-pass section (damping 1, at the high-pass cutoff).
    LowHigh,
    /// Type 5: a one-pole low-pass and that high-pass.
    PoleHigh,
    /// Type 1: a low-pass section and one with damping 1.
    LowLow,
    /// Types 2 and 3: a low-pass section and a one-pole low-pass at the cutoff (type 3: the section higher,
    /// [`crate::laws::filter_offset_cents`]).
    LowPole,
    /// Type 6: two high-pass sections.
    HighHigh,
    /// Type 7: one high-pass section.
    High,
    /// Type 10: a low-pass and a high-pass section with damping 1, spread about the cutoff by the width.
    Band,
    /// Type 8: two band-pass (state-variable band) sections in series at the cutoff.
    Band2,
    /// Type 16: two band-pass sections in parallel, the second shifted by the distance.
    DualBand,
    /// Type 11: one band-pass section.
    Band1,
    /// Type 12: two notch (low + high) sections in series.
    Notch2,
    /// Type 13: one notch section.
    Notch1,
    /// Type 14: two low-pass sections in parallel, the second shifted by the distance.
    DualLow,
    /// Type 15: two high-pass sections in parallel, the second shifted by the distance.
    DualHigh,
    /// Type 17: two notch sections in series, the second shifted by the distance.
    DualNotch,
    /// Types 19 and 20: a low-pass and a band-pass section in parallel.
    LowBand,
    /// Type 22: peaking resonant filter (PKG): flat passband with resonant bell peak at cutoff.
    Peaking,
    /// Type 23: 12 dB/oct smooth analog low-pass filter (LPF2).
    Lpf2,
    /// Type 24: 12 dB/oct ladder-style resonant low-pass filter (LPF3).
    Lpf3,
}

pub const FILTERS: usize = 21;

impl Filter {
    pub const ALL: [Self; FILTERS] = [
        Self::Thru,
        Self::LowPass2,
        Self::LowHigh,
        Self::PoleHigh,
        Self::LowLow,
        Self::LowPole,
        Self::HighHigh,
        Self::High,
        Self::Band,
        Self::Band2,
        Self::DualBand,
        Self::Band1,
        Self::Notch2,
        Self::Notch1,
        Self::DualLow,
        Self::DualHigh,
        Self::DualNotch,
        Self::LowBand,
        Self::Peaking,
        Self::Lpf2,
        Self::Lpf3,
    ];

    /// The sections of the reference's filter type; None: a type not built (it plays as [`Filter::Thru`]).
    pub const fn of(kind: i32) -> Option<Self> {
        Some(match kind {
            0 => Self::LowPass2,
            1 => Self::LowLow,
            2 | 3 => Self::LowPole,
            4 => Self::LowHigh,
            5 => Self::PoleHigh,
            6 => Self::HighHigh,
            7 => Self::High,
            8 => Self::Band2,
            9 | 18 | 21 => Self::Thru,
            10 => Self::Band,
            11 => Self::Band1,
            12 => Self::Notch2,
            13 => Self::Notch1,
            14 => Self::DualLow,
            15 => Self::DualHigh,
            16 => Self::DualBand,
            17 => Self::DualNotch,
            19 | 20 => Self::LowBand,
            22 => Self::Peaking,
            23 => Self::Lpf2,
            24 => Self::Lpf3,
            _ => return None,
        })
    }

    /// Two sections of one resonance, the second [`crate::params::Param::FilDistance`] above the first.
    pub const fn dual(self) -> bool {
        matches!(self, Self::DualBand | Self::DualLow | Self::DualHigh | Self::DualNotch | Self::LowBand)
    }
    /// The first section sits off the cutoff, by what the type, the cutoff and the resonance say.
    pub(crate) const fn spread(self) -> bool {
        matches!(self, Self::LowPole | Self::Band)
    }
    /// The second section is the fixed high-pass.
    pub(crate) const fn fixed_high(self) -> bool {
        matches!(self, Self::LowHigh | Self::PoleHigh)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// Four-point Hermite, for comparisons.
    Hermite,
    /// The 8-tap sinc bank (docs/design.md).
    Sinc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub channels: u8,
    pub filter: Filter,
}

/// The plans' pools.
pub(crate) const POOLS: usize = 2 * FILTERS;

/// Estimated instructions of a 128-frame block with no voice sounding.
pub const REST_COST: f64 = 192.0;

impl Plan {
    /// The index of the plan's pool.
    pub(crate) fn pool(self) -> usize {
        (if self.channels == 2 { FILTERS } else { 0 }) + self.filter as usize
    }
    pub(crate) fn of_pool(k: usize) -> Self {
        Self { channels: (k / FILTERS) as u8 + 1, filter: Filter::ALL[k % FILTERS] }
    }

    /// Estimated instructions of one element voice for one 128-frame block, measured with tools/cost/cg.sh
    /// (docs/cost.md), from 8 to 32 voices; the filtered plans while the filter envelope moves the cutoff (the costlier
    /// case). The Hermite plans without the filter are derived, not measured; those of types 1, 2-3, 6, 7 and 10 by type
    /// 0's difference; type 8 carries type 0's figure and the dual types type 8's.
    pub fn voice_cost(self, interpolation: Interpolation) -> f64 {
        #[rustfmt::skip]
        const COST: [[[u16; FILTERS]; 2]; 2] = [
            [
                [5785, 9080, 9241, 8364, 9703, 9161, 9347, 8617, 9511, 9080, 9511, 8617, 9080, 8617, 9511, 9511, 9511, 9511, 8617, 8617, 8617],
                [7502, 10985, 11157, 10343, 11499, 10947, 10987, 10249, 11357, 10985, 11357, 10249, 10985, 10249, 11357, 11357, 11357, 11357, 10249, 10249, 10249],
            ],
            [
                [6811, 12128, 12284, 10882, 12793, 11767, 12337, 10783, 12667, 12128, 12667, 10783, 12128, 10783, 12667, 12667, 12667, 12667, 10783, 10783, 10783],
                [8826, 13879, 14109, 12663, 14415, 13385, 13815, 12455, 14309, 13879, 14309, 12455, 13879, 12455, 14309, 14309, 14309, 14309, 12455, 12455, 12455],
            ],
        ];
        f64::from(
            COST[usize::from(self.channels == 2)][usize::from(interpolation == Interpolation::Sinc)]
                [self.filter as usize],
        )
    }
}
