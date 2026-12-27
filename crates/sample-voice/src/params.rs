// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parameters a sound carries, in the reference's raw units (docs/sound-format.md): one list an element
//! ([`Param`]), one for the part, the sound as a whole ([`Part`]). A row: name, the id the text form and the converter
//! use, low, high, default. An index is a blob's parameter number: the lists only ever grow at their ends. What the
//! engine reproduces of each is in docs/coverage.md; values it does not are reported by [`crate::coverage::gaps`].

/// A parameter's id and range.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub id: &'static str,
    pub lo: i16,
    pub hi: i16,
    pub default: i16,
}

macro_rules! params {
    ($(#[$doc:meta])* $name:ident, $values:ident, $defs:ident, $count:ident; $($p:ident $id:literal $lo:literal, $hi:literal, $def:literal;)*) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        pub enum $name { $($p),* }

        pub static $defs: [Def; $count] = [$(Def { id: $id, lo: $lo, hi: $hi, default: $def }),*];
        pub const $count: usize = [$($id),*].len();

        impl $name {
            pub fn find(id: &[u8]) -> Option<usize> {
                $defs.iter().position(|d| d.id.as_bytes() == id)
            }
        }

        /// The values, every one at its default to begin with.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $values(pub [i16; $count]);

        impl Default for $values {
            fn default() -> Self {
                Self(core::array::from_fn(|k| $defs[k].default))
            }
        }
        impl core::ops::Index<$name> for $values {
            type Output = i16;
            #[inline]
            fn index(&self, p: $name) -> &i16 {
                &self.0[p as usize]
            }
        }
        impl core::ops::IndexMut<$name> for $values {
            #[inline]
            fn index_mut(&mut self, p: $name) -> &mut i16 {
                &mut self.0[p as usize]
            }
        }
        impl $values {
            #[inline]
            pub fn get(&self, p: $name) -> i32 {
                i32::from(self[p])
            }
            /// The value `k` places after `p`'s, in the list's order.
            #[inline]
            pub fn after(&self, p: $name, k: usize) -> i32 {
                i32::from(self.0[p as usize + k])
            }
            /// `N` values from `p` on.
            #[inline]
            pub fn run<const N: usize>(&self, p: $name) -> [i32; N] {
                core::array::from_fn(|k| self.after(p, k))
            }
        }
    };
}

/// Controller boxes a part has, and key controller sets (driven by per-key pressure).
pub const BOXES: usize = 32;
pub const KEY_BOXES: usize = 4;

/// A controller box or key controller set as the part holds it.
#[derive(Clone, Copy, Debug)]
pub struct RawBox {
    /// Its first parameter's index in the part.
    pub at: usize,
    /// A box's source; a key controller set has none.
    pub source: Option<i32>,
    pub dest: i32,
    pub ratio: i32,
    pub bipolar: bool,
    pub bank: i32,
    pub curve: i32,
    pub params: [i32; 2],
}

impl PartValues {
    fn raw_box(&self, at: usize, source: Option<i32>) -> RawBox {
        let v: [i32; 7] = core::array::from_fn(|k| i32::from(self.0[at + usize::from(source.is_some()) + k]));
        let [dest, ratio, bipolar, bank, curve, p1, p2] = v;
        RawBox { at, source, dest, ratio, bipolar: bipolar != 0, bank, curve, params: [p1, p2] }
    }
    pub fn controller_box(&self, k: usize) -> RawBox {
        let at = if k < 16 { Part::Box1Src as usize + 8 * k } else { Part::Box17Src as usize + 8 * (k - 16) };
        self.raw_box(at, Some(i32::from(self.0[at])))
    }
    pub fn key_box(&self, k: usize) -> RawBox {
        self.raw_box(Part::KeyBox1Dst as usize + 7 * k, None)
    }
}

impl Element {
    /// Whether controller box `k` moves this element.
    #[inline]
    pub fn box_on(&self, k: usize) -> bool {
        (if k < 16 { self.after(Param::BoxSw1, k) } else { self.after(Param::BoxSw17, k - 16) }) != 0
    }
    /// Whether key controller set `k` does.
    #[inline]
    pub fn key_box_on(&self, k: usize) -> bool {
        self.after(Param::KeyBoxSw1, k) != 0
    }
}

params! {
    /// An element's parameters.
    Param, Element, PARAMS, PARAM_COUNT;

    // the list follows the reference's published parameter list; the ids are the sample-engine fork's opcode stems
    // The element parameters a sound carries, in the reference's raw units (sound format v0; v1 added the last seven).

    // amplitude envelope
    AmpEgInitialLevel "ampeg_initial_level" 0, 127, 0;
    AmpEgAttack "ampeg_attack" 0, 127, 0;
    AmpEgAttackLevel "ampeg_attack_level" 0, 127, 127;
    AmpEgDecay1 "ampeg_decay1" 0, 127, 64;
    AmpEgDecay1Level "ampeg_decay1_level" 0, 127, 127;
    AmpEgDecay2 "ampeg_decay2" 0, 127, 64;
    AmpEgDecay2Level "ampeg_decay2_level" 0, 127, 127;
    AmpEgRelease "ampeg_release" 0, 127, 50;
    AmpEgVelTimeSegments "ampeg_veltime_segments" 0, 4, 4;
    AmpEgVelTime "ampeg_veltime" -64, 63, 0;
    AmpEgKeyTime "ampeg_keytime" -64, 63, 0;
    AmpEgKeyTimeCenter "ampeg_keytime_center" 0, 127, 24;
    AmpEgKeyTimeRelease "ampeg_keytime_release" 0, 127, 64;
    // level: velocity response, element level and pan, level scaling by key
    AmpVelSens "amp_velsens" -64, 63, 0;
    AmpVelOffset "amp_veloffset" 0, 127, 0;
    AmpVelCurve "amp_velcurve" 0, 4, 3;
    AmpLevel "amp_level" 0, 127, 127;
    AmpPan "amp_pan" 0, 127, 64;
    AmpScalingKey1 "amp_scaling_key1" 0, 127, 36;
    AmpScalingKey2 "amp_scaling_key2" 0, 127, 48;
    AmpScalingKey3 "amp_scaling_key3" 0, 127, 60;
    AmpScalingKey4 "amp_scaling_key4" 0, 127, 72;
    AmpScalingOffset1 "amp_scaling_offset1" -128, 127, 0;
    AmpScalingOffset2 "amp_scaling_offset2" -128, 127, 0;
    AmpScalingOffset3 "amp_scaling_offset3" -128, 127, 0;
    AmpScalingOffset4 "amp_scaling_offset4" -128, 127, 0;
    AmpKeyFollow "amp_keyfollow" -64, 63, 0;
    // pitch envelope
    PitchEgHold "pitcheg_hold" 0, 127, 0;
    PitchEgAttack "pitcheg_attack" 0, 127, 40;
    PitchEgDecay1 "pitcheg_decay1" 0, 127, 64;
    PitchEgDecay2 "pitcheg_decay2" 0, 127, 64;
    PitchEgRelease "pitcheg_release" 0, 127, 64;
    PitchEgHoldLevel "pitcheg_hold_level" 0, 255, 128;
    PitchEgAttackLevel "pitcheg_attack_level" 0, 255, 128;
    PitchEgDecay1Level "pitcheg_decay1_level" 0, 255, 128;
    PitchEgDecay2Level "pitcheg_decay2_level" 0, 255, 128;
    PitchEgReleaseLevel "pitcheg_release_level" 0, 255, 128;
    PitchEgDepth "pitcheg_depth" -64, 63, 20;
    PitchEgVelTimeSegments "pitcheg_veltime_segments" 0, 4, 4;
    PitchEgVelTime "pitcheg_veltime" -64, 63, 0;
    PitchEgKeyTime "pitcheg_keytime" -64, 63, 0;
    PitchEgKeyTimeCenter "pitcheg_keytime_center" 0, 127, 60;
    PitchEgVelDepth "pitcheg_veldepth" -64, 63, 0;
    PitchEgVelDepthCurve "pitcheg_veldepth_curve" 0, 4, 2;
    // filter
    FilType "fil_type" 0, 24, 18;
    FilCutoff "fil_cutoff" 0, 1023, 1023;
    FilResonance "fil_resonance" 0, 127, 0;
    FilHpfCutoff "fil_hpf_cutoff" 0, 1023, 0;
    FilKeyFollow "fil_keyfollow" 0, 127, 74;
    FilGain "fil_gain" 0, 255, 230;
    FilVelSens "fil_velsens" -64, 63, 0;
    FilDistance "fil_distance" -128, 127, 0;
    // filter envelope
    FilEgHold "fileg_hold" 0, 127, 0;
    FilEgAttack "fileg_attack" 0, 127, 0;
    FilEgDecay1 "fileg_decay1" 0, 127, 64;
    FilEgDecay2 "fileg_decay2" 0, 127, 64;
    FilEgRelease "fileg_release" 0, 127, 80;
    FilEgHoldLevel "fileg_hold_level" 0, 255, 128;
    FilEgAttackLevel "fileg_attack_level" 0, 255, 255;
    FilEgDecay1Level "fileg_decay1_level" 0, 255, 255;
    FilEgDecay2Level "fileg_decay2_level" 0, 255, 255;
    FilEgReleaseLevel "fileg_release_level" 0, 255, 128;
    FilEgDepth "fileg_depth" -64, 63, 40;
    FilEgVelTimeSegments "fileg_veltime_segments" 0, 4, 4;
    FilEgVelTime "fileg_veltime" -64, 63, 0;
    FilEgKeyTime "fileg_keytime" -64, 63, 0;
    FilEgKeyTimeCenter "fileg_keytime_center" 0, 127, 24;
    FilEgVelDepth "fileg_veldepth" -64, 63, 0;
    FilEgVelDepthCurve "fileg_veldepth_curve" 0, 4, 2;
    // element LFO: mode 0 acts only through the mod wheel's controller sets (ratios); mode 1 (the
    // element's own settings) is not covered
    ElfoMode "elfo_mode" 0, 1, 0;
    ElfoPitchRatio "elfo_pitch_ratio" -128, 127, 0;
    ElfoAmpRatio "elfo_amp_ratio" -128, 127, 0;
    ElfoWave "elfo_wave" 0, 2, 1;
    ElfoSpeed "elfo_speed" 0, 63, 38;
    ElfoDelay "elfo_delay" 0, 127, 0;
    ElfoFade "elfo_fade" 0, 127, 0;
    ElfoKeyOnReset "elfo_keyon_reset" 0, 1, 1;
    ElfoPitchDepth "elfo_pitch_depth" 0, 127, 0;
    ElfoAmpDepth "elfo_amp_depth" 0, 127, 0;
    ElfoFilterDepth "elfo_filter_depth" 0, 127, 0;
    // element selection and timing
    TriggerMode "xa_control" 0, 7, 0;
    ElementGroup "element_group" 1, 8, 1;
    KeyOnDelay "keyon_delay" 0, 127, 0;
    KeyOnDelayNote "keyon_delay_note" 0, 21, 0;
    // sustain pedal: the half damper (an element whose release follows the pedal) and its release time
    HalfDamper "half_damper" 0, 1, 0;
    HalfDamperTime "half_damper_time" 0, 127, 127;
    // element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat
    // gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq)
    EqType "eq_type" 0, 5, 0;
    EqQ "eq_q" 0, 31, 0;
    EqFreq1 "eq_freq1" 0, 511, 54;
    // -12..+12 dB in 0.375 dB steps
    EqGain1 "eq_gain1" 32, 96, 64;
    EqFreq2 "eq_freq2" 0, 511, 231;
    EqGain2 "eq_gain2" 32, 96, 64;
    // the element's output: thru, to insertion A, to insertion B (a bus of its own when the part splits its outputs)
    ElementConnection "element_connection" 0, 2, 0;
    // the element's number in the reference's part (1-8; the converter writes it: it drops elements that are off)
    ElementNumber "element_number" 1, 128, 1;
    // the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on)
    BoxSw1 "box_sw1" 0, 1, 1;
    BoxSw2 "box_sw2" 0, 1, 1;
    BoxSw3 "box_sw3" 0, 1, 1;
    BoxSw4 "box_sw4" 0, 1, 1;
    BoxSw5 "box_sw5" 0, 1, 1;
    BoxSw6 "box_sw6" 0, 1, 1;
    BoxSw7 "box_sw7" 0, 1, 1;
    BoxSw8 "box_sw8" 0, 1, 1;
    BoxSw9 "box_sw9" 0, 1, 1;
    BoxSw10 "box_sw10" 0, 1, 1;
    BoxSw11 "box_sw11" 0, 1, 1;
    BoxSw12 "box_sw12" 0, 1, 1;
    BoxSw13 "box_sw13" 0, 1, 1;
    BoxSw14 "box_sw14" 0, 1, 1;
    BoxSw15 "box_sw15" 0, 1, 1;
    BoxSw16 "box_sw16" 0, 1, 1;
    // the high-pass cutoff's key follow (types 4 and 5): raw, 64 none
    FilHpfKeyFollow "fil_hpf_keyfollow" 0, 127, 64;
    // pitch key follow: cents a key about the centre note (raw, 96 = 100 cents, 64 = none) and the centre note
    PitchKeyFollow "pitch_keyfollow" 0, 127, 96;
    PitchKeyFollowCenter "pitch_keyfollow_center" 0, 127, 60;
    // filter cutoff scaling: four break points (keys) and their offsets (raw - 128 as displayed)
    FilScalingKey1 "fil_scaling_key1" 0, 127, 36;
    FilScalingKey2 "fil_scaling_key2" 0, 127, 48;
    FilScalingKey3 "fil_scaling_key3" 0, 127, 60;
    FilScalingKey4 "fil_scaling_key4" 0, 127, 72;
    FilScalingOffset1 "fil_scaling_offset1" -128, 127, 0;
    FilScalingOffset2 "fil_scaling_offset2" -128, 127, 0;
    FilScalingOffset3 "fil_scaling_offset3" -128, 127, 0;
    FilScalingOffset4 "fil_scaling_offset4" -128, 127, 0;
    // the part LFO in this element: its phase offset (0, 90, 120, 180, 240, 270 degrees), each destination slot's depth
    // ratio and the element's switch for each slot
    PlfoPhaseOffset "plfo_phase_offset" 0, 5, 0;
    PlfoRatio1 "plfo_ratio1" 0, 127, 127;
    PlfoRatio2 "plfo_ratio2" 0, 127, 127;
    PlfoRatio3 "plfo_ratio3" 0, 127, 127;
    PlfoBoxSw1 "plfo_box_sw1" 0, 1, 1;
    PlfoBoxSw2 "plfo_box_sw2" 0, 1, 1;
    PlfoBoxSw3 "plfo_box_sw3" 0, 1, 1;
    // the resonance's velocity sensitivity (as displayed)
    FilResVelSens "fil_res_velsens" -64, 63, 0;
    // the pitch's velocity sensitivity (as displayed)
    PitchVelSens "pitch_velsens" -64, 63, 0;
    // random pitch depth (raw)
    PitchRandom "pitch_random" 0, 127, 0;
    // sound format v1: the element's waveform (0 none, else 1 + its index in the sound's waveform ids), its key and
    // velocity limits, coarse tune (semitones) and fine tune (raw) as the expansion applies them (docs/sound-format.md)
    Waveform "waveform" 0, 73, 0;
    KeyLo "key_lo" 0, 127, 0;
    KeyHi "key_hi" 0, 127, 127;
    VelLo "vel_lo" 1, 127, 1;
    VelHi "vel_hi" 1, 127, 127;
    Coarse "coarse" -48, 48, 0;
    Fine "fine" -64, 63, 0;
    // random pan depth (raw): each note a whole number of raw pan steps, triangular within +-(depth + 1) / 2 (measured, D27), added to the
    // element's pan and the key bank's before the balance law
    PanRandom "pan_random" 0, 127, 0;
    // the element's velocity cross fade (raw 0-127, 0 none): the element's velocity limits widened by it for the
    // selection, and a straight line in amplitude from 0 at the widened edge to 1 at the limit (K55)
    VelXfade "vel_xfade" 0, 127, 0;
    // alternate pan depth (as displayed, -64..+63; 0 none): the sound's side flips at every note-on, the sign the first
    // side, the magnitude the depth in raw pan steps (+63: 64) added to the element pan before the balance law
    PanAlternate "pan_alternate" -64, 63, 0;
    // sound format v1 drum kits (docs/sound-format.md, "Drum kits"): the drum key parameters that no element parameter
    // expressed, in the reference's raw units. Defaults 0:
    // every sound without them is unchanged
    ReceiveNoteOff "receive_note_off" 0, 1, 0;
    AlternateGroup "alternate_group" 0, 127, 0;
    KeyOutput "key_output" 0, 95, 0;
    // scaling pan depth (-64..+63; 0 none, +63 acts as +64): raw pan steps shifted by key about key 60, added before clamp
    PanScaling "pan_scaling" -64, 63, 0;
    // fine tune key follow scaling sensitivity (-64..+63; 0 none, +63 acts as +64): scales fine tune by key about key 60
    FineKeyFollow "fine_keyfollow" -64, 63, 0;
    // sound format v1 drum kits: per-key assign mode (0 single: re-striking the key fades its earlier note at
    // 25 ms/60 dB; 1 multi, the default: notes stack). Default 1 leaves every existing sound unchanged
    KeyAssign "key_assign" 0, 1, 1;

    // controller boxes 17-32 element switches (appended to keep prior parameter indices stable; default 1)
    BoxSw17 "box_sw17" 0, 1, 1;
    BoxSw18 "box_sw18" 0, 1, 1;
    BoxSw19 "box_sw19" 0, 1, 1;
    BoxSw20 "box_sw20" 0, 1, 1;
    BoxSw21 "box_sw21" 0, 1, 1;
    BoxSw22 "box_sw22" 0, 1, 1;
    BoxSw23 "box_sw23" 0, 1, 1;
    BoxSw24 "box_sw24" 0, 1, 1;
    BoxSw25 "box_sw25" 0, 1, 1;
    BoxSw26 "box_sw26" 0, 1, 1;
    BoxSw27 "box_sw27" 0, 1, 1;
    BoxSw28 "box_sw28" 0, 1, 1;
    BoxSw29 "box_sw29" 0, 1, 1;
    BoxSw30 "box_sw30" 0, 1, 1;
    BoxSw31 "box_sw31" 0, 1, 1;
    BoxSw32 "box_sw32" 0, 1, 1;

    // key controller sets 1-4 element switches (appended to keep prior parameter indices stable; default 1)
    KeyBoxSw1 "key_box_sw1" 0, 1, 1;
    KeyBoxSw2 "key_box_sw2" 0, 1, 1;
    KeyBoxSw3 "key_box_sw3" 0, 1, 1;
    KeyBoxSw4 "key_box_sw4" 0, 1, 1;

    // random pan shape (not a reference parameter, #44): 0 the reference's distributions and 8-bit generator (the
    // default, so every saved sound plays unchanged); 1 even, 2 centre-weighted, 3 edge-weighted, 4 bias left,
    // 5 bias right, each over the reference distribution's reach at the depth and drawn from the engine's 32-bit generator
    PanRandomShape "pan_random_shape" 0, 5, 0;

    // per-element VA / SuperSAW / Noise oscillator (appended; default 0 = PCM, zero overhead)
    OscType "osc_type" 0, 7, 0;
    OscPw "osc_pw" 0, 127, 64;
    OscDetune "osc_detune" 0, 127, 32;
    OscMix "osc_mix" 0, 127, 64;
    // 2nd per-element LFO (appended; all depths default 0 = off)
    Elfo2Wave "elfo2_wave" 0, 8, 0;
    Elfo2Speed "elfo2_speed" 0, 127, 38;
    Elfo2TempoSync "elfo2_tempo_sync" 0, 1, 0;
    Elfo2Delay "elfo2_delay" 0, 127, 0;
    Elfo2Fade "elfo2_fade" 0, 127, 0;
    Elfo2PitchDepth "elfo2_pitch_depth" -64, 63, 0;
    Elfo2FilterDepth "elfo2_filter_depth" -64, 63, 0;
    Elfo2AmpDepth "elfo2_amp_depth" -64, 63, 0;
    Elfo2PanDepth "elfo2_pan_depth" -64, 63, 0;
    // per-element 16-step LFO (appended; default 0 = off)
    EstepMode "estep_mode" 0, 1, 0;
    EstepSpeed "estep_speed" 0, 127, 38;
    EstepTempoSync "estep_tempo_sync" 0, 1, 0;
    EstepSlope "estep_slope" 0, 3, 0;
    EstepCycle "estep_cycle" 1, 16, 16;
    EstepPitchDepth "estep_pitch_depth" -64, 63, 0;
    EstepFilterDepth "estep_filter_depth" -64, 63, 0;
    EstepAmpDepth "estep_amp_depth" -64, 63, 0;
    EstepStep1 "estep_step1" -64, 63, 0;
    EstepStep2 "estep_step2" -64, 63, 0;
    EstepStep3 "estep_step3" -64, 63, 0;
    EstepStep4 "estep_step4" -64, 63, 0;
    EstepStep5 "estep_step5" -64, 63, 0;
    EstepStep6 "estep_step6" -64, 63, 0;
    EstepStep7 "estep_step7" -64, 63, 0;
    EstepStep8 "estep_step8" -64, 63, 0;
    EstepStep9 "estep_step9" -64, 63, 0;
    EstepStep10 "estep_step10" -64, 63, 0;
    EstepStep11 "estep_step11" -64, 63, 0;
    EstepStep12 "estep_step12" -64, 63, 0;
    EstepStep13 "estep_step13" -64, 63, 0;
    EstepStep14 "estep_step14" -64, 63, 0;
    EstepStep15 "estep_step15" -64, 63, 0;
    EstepStep16 "estep_step16" -64, 63, 0;
}

params! {
    /// The part's parameters.
    Part, PartValues, PARTS, PART_COUNT;

    // the list follows the reference's published parameter list; the ids are the sample-engine fork's opcode stems
    BendUp "bend_up" -48, 24, 2;
    BendDown "bend_down" -48, 24, -2;
    Mono "mono" 0, 1, 0;
    // the portamento time, 0 off (the converter writes the reference's time when both switches are on)
    Portamento "portamento" 0, 127, 0;
    // the part's velocity sensitivity depth (64: as played)
    VelDepth "vel_depth" 0, 127, 64;
    // and offset (64: none)
    VelOffset "vel_offset" 0, 127, 64;
    // 1: elements to their connection's output port (the converter sets it)
    SplitOutputs "split_outputs" 0, 1, 0;
    // controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity
    // (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md
    Box1Src "box1_src" 0, 127, 1;
    Box1Dst "box1_dst" 0, 413, 0;
    Box1Ratio "box1_ratio" -128, 127, 0;
    Box1Pol "box1_pol" 0, 1, 0;
    Box1Bank "box1_bank" 0, 25, 0;
    Box1Curve "box1_curve" 0, 31, 0;
    Box1P1 "box1_p1" 0, 127, 5;
    Box1P2 "box1_p2" 0, 127, 0;
    Box2Src "box2_src" 0, 127, 1;
    Box2Dst "box2_dst" 0, 413, 0;
    Box2Ratio "box2_ratio" -128, 127, 0;
    Box2Pol "box2_pol" 0, 1, 0;
    Box2Bank "box2_bank" 0, 25, 0;
    Box2Curve "box2_curve" 0, 31, 0;
    Box2P1 "box2_p1" 0, 127, 5;
    Box2P2 "box2_p2" 0, 127, 0;
    Box3Src "box3_src" 0, 127, 1;
    Box3Dst "box3_dst" 0, 413, 0;
    Box3Ratio "box3_ratio" -128, 127, 0;
    Box3Pol "box3_pol" 0, 1, 0;
    Box3Bank "box3_bank" 0, 25, 0;
    Box3Curve "box3_curve" 0, 31, 0;
    Box3P1 "box3_p1" 0, 127, 5;
    Box3P2 "box3_p2" 0, 127, 0;
    Box4Src "box4_src" 0, 127, 1;
    Box4Dst "box4_dst" 0, 413, 0;
    Box4Ratio "box4_ratio" -128, 127, 0;
    Box4Pol "box4_pol" 0, 1, 0;
    Box4Bank "box4_bank" 0, 25, 0;
    Box4Curve "box4_curve" 0, 31, 0;
    Box4P1 "box4_p1" 0, 127, 5;
    Box4P2 "box4_p2" 0, 127, 0;
    Box5Src "box5_src" 0, 127, 1;
    Box5Dst "box5_dst" 0, 413, 0;
    Box5Ratio "box5_ratio" -128, 127, 0;
    Box5Pol "box5_pol" 0, 1, 0;
    Box5Bank "box5_bank" 0, 25, 0;
    Box5Curve "box5_curve" 0, 31, 0;
    Box5P1 "box5_p1" 0, 127, 5;
    Box5P2 "box5_p2" 0, 127, 0;
    Box6Src "box6_src" 0, 127, 1;
    Box6Dst "box6_dst" 0, 413, 0;
    Box6Ratio "box6_ratio" -128, 127, 0;
    Box6Pol "box6_pol" 0, 1, 0;
    Box6Bank "box6_bank" 0, 25, 0;
    Box6Curve "box6_curve" 0, 31, 0;
    Box6P1 "box6_p1" 0, 127, 5;
    Box6P2 "box6_p2" 0, 127, 0;
    Box7Src "box7_src" 0, 127, 1;
    Box7Dst "box7_dst" 0, 413, 0;
    Box7Ratio "box7_ratio" -128, 127, 0;
    Box7Pol "box7_pol" 0, 1, 0;
    Box7Bank "box7_bank" 0, 25, 0;
    Box7Curve "box7_curve" 0, 31, 0;
    Box7P1 "box7_p1" 0, 127, 5;
    Box7P2 "box7_p2" 0, 127, 0;
    Box8Src "box8_src" 0, 127, 1;
    Box8Dst "box8_dst" 0, 413, 0;
    Box8Ratio "box8_ratio" -128, 127, 0;
    Box8Pol "box8_pol" 0, 1, 0;
    Box8Bank "box8_bank" 0, 25, 0;
    Box8Curve "box8_curve" 0, 31, 0;
    Box8P1 "box8_p1" 0, 127, 5;
    Box8P2 "box8_p2" 0, 127, 0;
    Box9Src "box9_src" 0, 127, 1;
    Box9Dst "box9_dst" 0, 413, 0;
    Box9Ratio "box9_ratio" -128, 127, 0;
    Box9Pol "box9_pol" 0, 1, 0;
    Box9Bank "box9_bank" 0, 25, 0;
    Box9Curve "box9_curve" 0, 31, 0;
    Box9P1 "box9_p1" 0, 127, 5;
    Box9P2 "box9_p2" 0, 127, 0;
    Box10Src "box10_src" 0, 127, 1;
    Box10Dst "box10_dst" 0, 413, 0;
    Box10Ratio "box10_ratio" -128, 127, 0;
    Box10Pol "box10_pol" 0, 1, 0;
    Box10Bank "box10_bank" 0, 25, 0;
    Box10Curve "box10_curve" 0, 31, 0;
    Box10P1 "box10_p1" 0, 127, 5;
    Box10P2 "box10_p2" 0, 127, 0;
    Box11Src "box11_src" 0, 127, 1;
    Box11Dst "box11_dst" 0, 413, 0;
    Box11Ratio "box11_ratio" -128, 127, 0;
    Box11Pol "box11_pol" 0, 1, 0;
    Box11Bank "box11_bank" 0, 25, 0;
    Box11Curve "box11_curve" 0, 31, 0;
    Box11P1 "box11_p1" 0, 127, 5;
    Box11P2 "box11_p2" 0, 127, 0;
    Box12Src "box12_src" 0, 127, 1;
    Box12Dst "box12_dst" 0, 413, 0;
    Box12Ratio "box12_ratio" -128, 127, 0;
    Box12Pol "box12_pol" 0, 1, 0;
    Box12Bank "box12_bank" 0, 25, 0;
    Box12Curve "box12_curve" 0, 31, 0;
    Box12P1 "box12_p1" 0, 127, 5;
    Box12P2 "box12_p2" 0, 127, 0;
    Box13Src "box13_src" 0, 127, 1;
    Box13Dst "box13_dst" 0, 413, 0;
    Box13Ratio "box13_ratio" -128, 127, 0;
    Box13Pol "box13_pol" 0, 1, 0;
    Box13Bank "box13_bank" 0, 25, 0;
    Box13Curve "box13_curve" 0, 31, 0;
    Box13P1 "box13_p1" 0, 127, 5;
    Box13P2 "box13_p2" 0, 127, 0;
    Box14Src "box14_src" 0, 127, 1;
    Box14Dst "box14_dst" 0, 413, 0;
    Box14Ratio "box14_ratio" -128, 127, 0;
    Box14Pol "box14_pol" 0, 1, 0;
    Box14Bank "box14_bank" 0, 25, 0;
    Box14Curve "box14_curve" 0, 31, 0;
    Box14P1 "box14_p1" 0, 127, 5;
    Box14P2 "box14_p2" 0, 127, 0;
    Box15Src "box15_src" 0, 127, 1;
    Box15Dst "box15_dst" 0, 413, 0;
    Box15Ratio "box15_ratio" -128, 127, 0;
    Box15Pol "box15_pol" 0, 1, 0;
    Box15Bank "box15_bank" 0, 25, 0;
    Box15Curve "box15_curve" 0, 31, 0;
    Box15P1 "box15_p1" 0, 127, 5;
    Box15P2 "box15_p2" 0, 127, 0;
    Box16Src "box16_src" 0, 127, 1;
    Box16Dst "box16_dst" 0, 413, 0;
    Box16Ratio "box16_ratio" -128, 127, 0;
    Box16Pol "box16_pol" 0, 1, 0;
    Box16Bank "box16_bank" 0, 25, 0;
    Box16Curve "box16_curve" 0, 31, 0;
    Box16P1 "box16_p1" 0, 127, 5;
    Box16P2 "box16_p2" 0, 127, 0;
    // the part's knob values 1-8 (raw 0-1023, the reference's default 512): where the shell's knob parameters start
    Knob1 "knob1" 0, 1023, 512;
    Knob2 "knob2" 0, 1023, 512;
    Knob3 "knob3" 0, 1023, 512;
    Knob4 "knob4" 0, 1023, 512;
    Knob5 "knob5" 0, 1023, 512;
    Knob6 "knob6" 0, 1023, 512;
    Knob7 "knob7" 0, 1023, 512;
    Knob8 "knob8" 0, 1023, 512;
    // the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty
    // 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270
    // degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on,
    // 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle
    // (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth
    LfoWave "plfo_wave" 0, 12, 0;
    LfoSpeed "plfo_speed" 0, 63, 32;
    LfoPhase "plfo_phase" 0, 5, 0;
    LfoTempoSync "plfo_tempo_sync" 0, 1, 0;
    LfoTempoSpeed "plfo_tempo_speed" 0, 24, 11;
    LfoDelay "plfo_delay" 0, 127, 0;
    LfoFadeIn "plfo_fade_in" 0, 127, 0;
    LfoHold "plfo_hold" 0, 127, 127;
    LfoFadeOut "plfo_fade_out" 0, 127, 64;
    LfoKeyOnReset "plfo_keyon_reset" 0, 2, 2;
    LfoDst1 "plfo_dst1" 0, 127, 2;
    LfoDepth1 "plfo_depth1" 0, 127, 0;
    LfoDst2 "plfo_dst2" 0, 127, 4;
    LfoDepth2 "plfo_depth2" 0, 127, 0;
    LfoDst3 "plfo_dst3" 0, 127, 4;
    LfoDepth3 "plfo_depth3" 0, 127, 0;
    LfoUserCycle "plfo_user_cycle" 0, 6, 6;
    LfoUserSlope "plfo_user_slope" 0, 3, 0;
    LfoUserStep1 "plfo_user_step1" -64, 63, 0;
    LfoUserStep2 "plfo_user_step2" -64, 63, 0;
    LfoUserStep3 "plfo_user_step3" -64, 63, 0;
    LfoUserStep4 "plfo_user_step4" -64, 63, 0;
    LfoUserStep5 "plfo_user_step5" -64, 63, 0;
    LfoUserStep6 "plfo_user_step6" -64, 63, 0;
    LfoUserStep7 "plfo_user_step7" -64, 63, 0;
    LfoUserStep8 "plfo_user_step8" -64, 63, 0;
    LfoUserStep9 "plfo_user_step9" -64, 63, 0;
    LfoUserStep10 "plfo_user_step10" -64, 63, 0;
    LfoUserStep11 "plfo_user_step11" -64, 63, 0;
    LfoUserStep12 "plfo_user_step12" -64, 63, 0;
    LfoUserStep13 "plfo_user_step13" -64, 63, 0;
    LfoUserStep14 "plfo_user_step14" -64, 63, 0;
    LfoUserStep15 "plfo_user_step15" -64, 63, 0;
    LfoUserStep16 "plfo_user_step16" -64, 63, 0;
    LfoRandomSpeed "plfo_random_speed" 0, 127, 0;
    // the part's offsets on its elements (raw, as displayed): the cutoff, 8 index steps a unit, the resonance 2 steps a unit
    CutoffOffset "part_cutoff" -64, 63, 0;
    ResonanceOffset "part_resonance" -64, 63, 0;
    // the part's filter envelope depth offset (as displayed): 2 depth steps a unit
    FegDepthOffset "part_feg_depth" -64, 63, 0;
    // the part's key assign: 0 single (a note ends the sound's notes already sounding on its key), 1 multi (they stack); the
    // reference stores 0 single, 1 multi. Multi is the default: sounds played so before the parameter existed
    KeyAssign "key_assign" 0, 1, 1;
    // the portamento mode (the reference's Portamento Mode: 0 fingered, a note glides only while another key of the sound is down;
    // 1 full-time, every note) and time mode (Portamento Time Mode: 0 rate 1, 1 time 1, 2 rate 2, 3 time 2); the reference's
    // defaults, full-time and rate 1. Appended: every part parameter index before them keeps its meaning
    PortamentoMode "portamento_mode" 0, 1, 1;
    PortamentoTimeMode "portamento_time_mode" 0, 3, 0;
    // sound format v1 drum kits (docs/sound-format.md, "Drum kits"): 1 the sound's elements are drum keys, one per key
    // (the reference's drum part, 73 keys C0..C6)
    DrumKit "drum_kit" 0, 1, 0;
    // the part's detune (-128..+127; 0 none, +127 acts as +128): trunc(d * 50 / 128) cents added to every voice
    Detune "detune" -128, 127, 0;

    // controller boxes 17-32 (appended to keep prior part parameter indices stable)
    Box17Src "box17_src" 0, 127, 1;
    Box17Dst "box17_dst" 0, 413, 0;
    Box17Ratio "box17_ratio" -128, 127, 0;
    Box17Pol "box17_pol" 0, 1, 0;
    Box17Bank "box17_bank" 0, 25, 0;
    Box17Curve "box17_curve" 0, 31, 0;
    Box17P1 "box17_p1" 0, 127, 5;
    Box17P2 "box17_p2" 0, 127, 0;
    Box18Src "box18_src" 0, 127, 1;
    Box18Dst "box18_dst" 0, 413, 0;
    Box18Ratio "box18_ratio" -128, 127, 0;
    Box18Pol "box18_pol" 0, 1, 0;
    Box18Bank "box18_bank" 0, 25, 0;
    Box18Curve "box18_curve" 0, 31, 0;
    Box18P1 "box18_p1" 0, 127, 5;
    Box18P2 "box18_p2" 0, 127, 0;
    Box19Src "box19_src" 0, 127, 1;
    Box19Dst "box19_dst" 0, 413, 0;
    Box19Ratio "box19_ratio" -128, 127, 0;
    Box19Pol "box19_pol" 0, 1, 0;
    Box19Bank "box19_bank" 0, 25, 0;
    Box19Curve "box19_curve" 0, 31, 0;
    Box19P1 "box19_p1" 0, 127, 5;
    Box19P2 "box19_p2" 0, 127, 0;
    Box20Src "box20_src" 0, 127, 1;
    Box20Dst "box20_dst" 0, 413, 0;
    Box20Ratio "box20_ratio" -128, 127, 0;
    Box20Pol "box20_pol" 0, 1, 0;
    Box20Bank "box20_bank" 0, 25, 0;
    Box20Curve "box20_curve" 0, 31, 0;
    Box20P1 "box20_p1" 0, 127, 5;
    Box20P2 "box20_p2" 0, 127, 0;
    Box21Src "box21_src" 0, 127, 1;
    Box21Dst "box21_dst" 0, 413, 0;
    Box21Ratio "box21_ratio" -128, 127, 0;
    Box21Pol "box21_pol" 0, 1, 0;
    Box21Bank "box21_bank" 0, 25, 0;
    Box21Curve "box21_curve" 0, 31, 0;
    Box21P1 "box21_p1" 0, 127, 5;
    Box21P2 "box21_p2" 0, 127, 0;
    Box22Src "box22_src" 0, 127, 1;
    Box22Dst "box22_dst" 0, 413, 0;
    Box22Ratio "box22_ratio" -128, 127, 0;
    Box22Pol "box22_pol" 0, 1, 0;
    Box22Bank "box22_bank" 0, 25, 0;
    Box22Curve "box22_curve" 0, 31, 0;
    Box22P1 "box22_p1" 0, 127, 5;
    Box22P2 "box22_p2" 0, 127, 0;
    Box23Src "box23_src" 0, 127, 1;
    Box23Dst "box23_dst" 0, 413, 0;
    Box23Ratio "box23_ratio" -128, 127, 0;
    Box23Pol "box23_pol" 0, 1, 0;
    Box23Bank "box23_bank" 0, 25, 0;
    Box23Curve "box23_curve" 0, 31, 0;
    Box23P1 "box23_p1" 0, 127, 5;
    Box23P2 "box23_p2" 0, 127, 0;
    Box24Src "box24_src" 0, 127, 1;
    Box24Dst "box24_dst" 0, 413, 0;
    Box24Ratio "box24_ratio" -128, 127, 0;
    Box24Pol "box24_pol" 0, 1, 0;
    Box24Bank "box24_bank" 0, 25, 0;
    Box24Curve "box24_curve" 0, 31, 0;
    Box24P1 "box24_p1" 0, 127, 5;
    Box24P2 "box24_p2" 0, 127, 0;
    Box25Src "box25_src" 0, 127, 1;
    Box25Dst "box25_dst" 0, 413, 0;
    Box25Ratio "box25_ratio" -128, 127, 0;
    Box25Pol "box25_pol" 0, 1, 0;
    Box25Bank "box25_bank" 0, 25, 0;
    Box25Curve "box25_curve" 0, 31, 0;
    Box25P1 "box25_p1" 0, 127, 5;
    Box25P2 "box25_p2" 0, 127, 0;
    Box26Src "box26_src" 0, 127, 1;
    Box26Dst "box26_dst" 0, 413, 0;
    Box26Ratio "box26_ratio" -128, 127, 0;
    Box26Pol "box26_pol" 0, 1, 0;
    Box26Bank "box26_bank" 0, 25, 0;
    Box26Curve "box26_curve" 0, 31, 0;
    Box26P1 "box26_p1" 0, 127, 5;
    Box26P2 "box26_p2" 0, 127, 0;
    Box27Src "box27_src" 0, 127, 1;
    Box27Dst "box27_dst" 0, 413, 0;
    Box27Ratio "box27_ratio" -128, 127, 0;
    Box27Pol "box27_pol" 0, 1, 0;
    Box27Bank "box27_bank" 0, 25, 0;
    Box27Curve "box27_curve" 0, 31, 0;
    Box27P1 "box27_p1" 0, 127, 5;
    Box27P2 "box27_p2" 0, 127, 0;
    Box28Src "box28_src" 0, 127, 1;
    Box28Dst "box28_dst" 0, 413, 0;
    Box28Ratio "box28_ratio" -128, 127, 0;
    Box28Pol "box28_pol" 0, 1, 0;
    Box28Bank "box28_bank" 0, 25, 0;
    Box28Curve "box28_curve" 0, 31, 0;
    Box28P1 "box28_p1" 0, 127, 5;
    Box28P2 "box28_p2" 0, 127, 0;
    Box29Src "box29_src" 0, 127, 1;
    Box29Dst "box29_dst" 0, 413, 0;
    Box29Ratio "box29_ratio" -128, 127, 0;
    Box29Pol "box29_pol" 0, 1, 0;
    Box29Bank "box29_bank" 0, 25, 0;
    Box29Curve "box29_curve" 0, 31, 0;
    Box29P1 "box29_p1" 0, 127, 5;
    Box29P2 "box29_p2" 0, 127, 0;
    Box30Src "box30_src" 0, 127, 1;
    Box30Dst "box30_dst" 0, 413, 0;
    Box30Ratio "box30_ratio" -128, 127, 0;
    Box30Pol "box30_pol" 0, 1, 0;
    Box30Bank "box30_bank" 0, 25, 0;
    Box30Curve "box30_curve" 0, 31, 0;
    Box30P1 "box30_p1" 0, 127, 5;
    Box30P2 "box30_p2" 0, 127, 0;
    Box31Src "box31_src" 0, 127, 1;
    Box31Dst "box31_dst" 0, 413, 0;
    Box31Ratio "box31_ratio" -128, 127, 0;
    Box31Pol "box31_pol" 0, 1, 0;
    Box31Bank "box31_bank" 0, 25, 0;
    Box31Curve "box31_curve" 0, 31, 0;
    Box31P1 "box31_p1" 0, 127, 5;
    Box31P2 "box31_p2" 0, 127, 0;
    Box32Src "box32_src" 0, 127, 1;
    Box32Dst "box32_dst" 0, 413, 0;
    Box32Ratio "box32_ratio" -128, 127, 0;
    Box32Pol "box32_pol" 0, 1, 0;
    Box32Bank "box32_bank" 0, 25, 0;
    Box32Curve "box32_curve" 0, 31, 0;
    Box32P1 "box32_p1" 0, 127, 5;
    Box32P2 "box32_p2" 0, 127, 0;
    // micro tuning: preset scales 0-12 (0 equal temperament, 1-5 pure/well temperaments, 6 quarter-tone shift,
    // 7 1/4 tone, 8 1/8 tone, 9 Indian, 10-12 Arabic 1-3) and root 0-11 (C-B); user/library tables 13-212 reported
    TuningScale "tuning_scale" 0, 212, 0;
    TuningRoot "tuning_root" 0, 11, 0;
    // element pan switch: 1 on (default; elements pan by amp_pan + random/alternate/scaling), 0 off (elements pan centred)
    ElementPanSw "el_pan_sw" 0, 1, 1;
    // key controller sets 1-4 (per-key polyphonic aftertouch), raw: destination (key-controller number 1-58; 0 off),
    // ratio, polarity (0 unipolar, 1 bipolar), curve bank, curve type and parameters
    KeyBox1Dst "key_box1_dst" 0, 58, 0;
    KeyBox1Ratio "key_box1_ratio" -128, 127, 0;
    KeyBox1Pol "key_box1_pol" 0, 1, 0;
    KeyBox1Bank "key_box1_bank" 0, 25, 0;
    KeyBox1Curve "key_box1_curve" 0, 31, 0;
    KeyBox1P1 "key_box1_p1" 0, 127, 5;
    KeyBox1P2 "key_box1_p2" 0, 127, 0;
    KeyBox2Dst "key_box2_dst" 0, 58, 0;
    KeyBox2Ratio "key_box2_ratio" -128, 127, 0;
    KeyBox2Pol "key_box2_pol" 0, 1, 0;
    KeyBox2Bank "key_box2_bank" 0, 25, 0;
    KeyBox2Curve "key_box2_curve" 0, 31, 0;
    KeyBox2P1 "key_box2_p1" 0, 127, 5;
    KeyBox2P2 "key_box2_p2" 0, 127, 0;
    KeyBox3Dst "key_box3_dst" 0, 58, 0;
    KeyBox3Ratio "key_box3_ratio" -128, 127, 0;
    KeyBox3Pol "key_box3_pol" 0, 1, 0;
    KeyBox3Bank "key_box3_bank" 0, 25, 0;
    KeyBox3Curve "key_box3_curve" 0, 31, 0;
    KeyBox3P1 "key_box3_p1" 0, 127, 5;
    KeyBox3P2 "key_box3_p2" 0, 127, 0;
    KeyBox4Dst "key_box4_dst" 0, 58, 0;
    KeyBox4Ratio "key_box4_ratio" -128, 127, 0;
    KeyBox4Pol "key_box4_pol" 0, 1, 0;
    KeyBox4Bank "key_box4_bank" 0, 25, 0;
    KeyBox4Curve "key_box4_curve" 0, 31, 0;
    KeyBox4P1 "key_box4_p1" 0, 127, 5;
    KeyBox4P2 "key_box4_p2" 0, 127, 0;
    // the part LFO's loop (the reference's LFO Loop Switch): 1 it repeats; 0 it plays one cycle from its start and then holds
    // the wave's value at that cycle's end. Appended: every part parameter index before it keeps its meaning
    LfoLoop "plfo_loop" 0, 1, 1;
    // paired-element structures for (0<->1) and (2<->3): 0 off, 1 sync, 2 ring, 3 xmod, 4 booster
    Pair01Structure "pair01_structure" 0, 4, 0;
    Pair01Depth "pair01_depth" 0, 127, 64;
    Pair23Structure "pair23_structure" 0, 4, 0;
    Pair23Depth "pair23_depth" 0, 127, 64;
}
