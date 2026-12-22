// SPDX-License-Identifier: AGPL-3.0-or-later
// Laws this engine measured on the reference itself (docs/acceptance.md), beside the fork's in laws.h.
#pragma once
#include <cstdint>

namespace pcm {
namespace laws {

// A release's end: a straight line in dB at the release's rate down to here, where the voice ends
// (measured on the reference at release 96, 104 and 112, element levels 127 and 64: -96.45 dB re the
// envelope's full scale; docs/acceptance.md (e))
constexpr double kReleaseEndDb = -96.45;

// A key assign Single re-struck key: the sound's earlier note on the key falls on a straight line in dB from
// the new note's onset, at 25 ms per 60 dB (2.3-2.6 dB a ms measured), from the level it stands at, down to
// the release's end; the same whether that note is held, released or held by the pedal, and whatever the
// element's release time (measured: data/measurements/single-retrigger-2026-12-04/README.md)
constexpr double kSingleRetriggerSecondsPer60dB = 0.025;

// The filter envelope's release time at an index as a share of the pitch envelope's (1.5 x the
// decay table's time per 60 dB): measured, periodic in the index's place within its octave of 8.
float filterReleaseFactor(int32_t index) noexcept;

// Elements 2-8 play 15 steps of 0.375 dB below element 1 when their filter is thru (measured on
// sines: element 2, 2 with element 1 off, and 8 all -5.63 dB, whatever the filter gain; with a filter
// elements 1 and 2 are alike; docs/acceptance.md (i))
constexpr double kThruElementDb = -5.625;

// ---- the part's velocity ----
// The part's velocity sensitivity depth and offset (raw 0-127, 64 neutral) move a note's velocity, on the
// 0-2047 scale of scale2048(): scale2048(v) x scale2048(depth) / 1024 + 2 (scale2048(offset) - 1024),
// truncated, clamped to 0-2047 (measured: docs/acceptance.md (h)). Every use of the note's velocity sees
// it: element velocity limits, level, filter and envelope velocity laws.
int32_t partVelocity2048(int velocity, int32_t depth, int32_t offset) noexcept;
// A velocity on that scale back to 1-127: the highest step at or below it (for the velocity limits and
// the laws that take steps)
int velocityFrom2048(int32_t velocity2048) noexcept;

// ---- interpolation ----
// The interpolation kernel's cutoff, as a share of the source's Nyquist, for a transposition (source
// frames per output frame at 44.1 kHz): measured on the reference (docs/acceptance.md (f)). At the
// root the reference passes the source unchanged and below it keeps one response (1.0 for both);
// above the root the cutoff follows the step.
float kernelCutoff(double transposition) noexcept;

// ---- element EQ ----
// The element EQ for one voice as one biquad at the host's rate (a0 = 1), from the raw type, Q, frequencies
// and gains (measured on white noise through type 0 wide open: docs/acceptance.md (k)). Type 0 (2-band):
// a first-order low shelf (frequency 1, gain 1) times a first-order high shelf (frequency 2, gain 2); type 1
// (P.EQ): a peak at frequency 1, gain 1, Q. Gains (raw - 64) x 0.375 dB. False when the EQ leaves the sound
// unchanged (types 2-5: Boost6/12/18 are flat gains the voice's level carries; 5 thru; 0 dB).
struct Biquad { double b0 = 1, b1 = 0, b2 = 0, a1 = 0, a2 = 0; };
bool elementEq(int type, int q, int freq1, int gain1, int freq2, int gain2, double sampleRate, Biquad& out) noexcept;
// The frequency table every band reads (Hz at a raw value, its low 8 bits) and the peak's Q at a raw Q.
double eqHz(int raw) noexcept;
double eqPeakQ(int raw) noexcept;

// ---- the element LFO's depth (reference mode) ----
// Peak to peak, from the box output o driving it (o = c x ratio / 8, any source; the mod wheel's elfo_pitch_ratio and
// elfo_amp_ratio as boxes): the pitch in cents (nothing for o <= 32, and for a negative o), the amplitude in dB (nothing for o <= 0).
float elfoPitchDepthCents(float o) noexcept;
float elfoAmpDepthDb(float o) noexcept;
// Element LFO rate in Hz at a base rate and raw speed offset steps (box 63 and part LFO destination 69).
float elfoSpeedHz(float baseHz, float steps) noexcept;

// ---- filter cutoff scaling ----
// Index steps added to the cutoff at a key: the offset at the key (linear between the break points, flat beyond) x 3.125.
float cutoffScalingSteps(const int16_t* keys, const int16_t* offsets, int key) noexcept;

// ---- resonance velocity sensitivity ----
// The resonance at a velocity (1-127): the element's less |s| x (127 - v) / 126 for a positive sensitivity s (+63 as
// +64), |s| x (v - 1) / 126 for a negative one, rounded, within 0-127 (measured: docs/acceptance.md (s))
int resonanceAtVelocity(int resonance, int sensitivity, int velocity) noexcept;

// ---- pitch velocity sensitivity ----
// Cents a note at velocity v (1-127) moves: v x s x 1200 / 8192 (an octave at velocity 128 and sensitivity 64; +63 as +64)
float pitchVelocityCents(int sensitivity, int velocity) noexcept;

// Cents of a random pitch draw: a whole number k of 18.75 cents, uniform within +-(depth - 1) / 4 (`draw`: 24 random bits)
float randomPitchCents(int depth, uint32_t draw) noexcept;
// Raw pan steps of a random pan draw: a whole number, from the reference's distribution for the depth (`draw`: a byte of
// the reference's generator, panDrawStep)
int randomPanSteps(int depth, uint8_t draw) noexcept;
// The reference's random generator, one step: an 8-bit linear congruential generator (x 179 + 17, mod 256), which from
// 0 visits 128 of the 256 bytes, odd and even in turn; each element voice steps it twice and takes the first as its pan draw
inline uint8_t panDrawStep(uint8_t x) noexcept { return uint8_t(x * 179u + 17u); }
// Raw pan steps of the alternate pan depth (-64..63; +63 moves 64), signed for the note's side (`side`: 0 the parameter's
// sign, 1 the other; measured, docs/acceptance.md (v))
int alternatePanSteps(int depth, int side) noexcept;

// ---- pitch key follow ----
float pitchKeyFollowCents(int raw) noexcept;  // cents a key at a raw sensitivity (96: 100, 64: 0)

// ---- high-pass key follow ----
float hpfKeyCents(int keyFollow, int key) noexcept;  // cents the high-pass cutoff moves at a key

// ---- controller boxes ----
// A box's output (measured: docs/acceptance.md (l)): (curve(c) + o - 1024) x ratio / 8 within +-8192, c the source on
// 0..1024, o 1024 unipolar or 512 bipolar, ratio raw +127 counting as +128. A destination moves by the sum over its
// boxes of trunc(output x span / 8192) (each box truncated toward zero), within +-span.
// The source maps: a controller value v (0-127) is 8 v up to 64, then 512 + (v - 64) x 512 / 63 truncated (1024 at 127); the
// pitch bend its 14-bit value / 16.
float boxSource(int v127) noexcept;
// The part's own sources at x (0..1, the shell's parameters): the ribbon (6) as its controller, CC 16 at round(127 x);
// knobs 1-8 (8-15) at the raw knob value round(1023 x); switches 1-2 (16, 17) off or on; the motion sequence lanes 1-4
// (18-21) on the knobs' scale, 0 while the lane is off (measured: docs/acceptance.md (z)).
float controlSource(int source, float x) noexcept;
// The sources a box may read: 0-4 and 6-21 (the foot switch, 5, and the envelope followers, 22-39, are not built).
constexpr bool boxSourceBuilt(int source) noexcept { return (source >= 0 && source <= 4) || (source >= 6 && source <= 21); }
// The measured curves (bank 0; parameter 2 for type 2 only): their value at c (0..1024, negative for the falling types), straight between
// the wheel's 128 values (boxSource); -1 for one not measured.
int boxCurve(int bank, int type, int p1, int p2) noexcept;
float boxCurveAt(int curve, float c) noexcept;
// The destinations the core moves: the reference's number, the span (raw steps of a full box) in the
// destination's unit (index, or cents for the tunings). The first kLiveDests move a sounding voice at every control
// step; the others are read when the note starts (the filter envelope's depth: measured so).
// The element LFO's pitch and amplitude depth (destinations 64 and 65) take the box output itself (span 8192), summed with the
// mod wheel's element LFO ratios, into elfoPitchDepthCents / elfoAmpDepthDb.
// The filter envelope's attack and decay 1 times (destinations 81 and 82) take raw index steps (span 128), read at
// note-on: the box set's slots sum and clamp to -128..127, and the sum is added to the element's time byte.
// The amplitude envelope's decay 1 and decay 2 times (76 and 77), the pitch envelope's hold, attack, decay 1 and
// decay 2 times (70-73), and the filter envelope's hold and decay 2 times (80 and 83) take raw index steps (span 128),
// read at note-on and added to the element's bytes, each sum clamped to 0..127. The pitch and filter envelopes' release
// times (74 and 84) take raw index steps (span 128), read at the note-off, added to the element's byte, clamped to 0..127.
enum BoxDest : uint8_t { BoxCutoff, BoxResonance, BoxLevel, BoxCoarse, BoxFine, BoxHpf, BoxFegDepth, BoxElfoPitch, BoxElfoAmp, BoxAegAttack, BoxAegRelease, BoxLfoDepth1, BoxFegAttack, BoxFegDecay1, BoxAegDecay1, BoxAegDecay2, BoxFegDecay2, BoxFegRelease, BoxPortaTime, BoxMonoPoly, BoxPartPitch, BoxLfoSpeed, BoxLfoDepth2, BoxLfoDepth3, BoxPan, BoxElfoSpeed, BoxElfoFilter, BoxKeyOnDelay, BoxPegDepth, BoxPegHold, BoxPegAttack, BoxPegDecay1, BoxPegDecay2, BoxPegRelease, BoxFegHold, kBoxDests };
constexpr int kLiveDests = 6;
// The part LFO's slot 1 depth (destination 57) takes raw depth steps (span 128), read at every control step.
int boxDest(int reference) noexcept;  // -1: not built
// Destinations outside the engine: the insertion effects' parameters (1-48), the sends (50, 51), the part's volume (55), the
// arpeggio and the motion sequence (356-374) and the rotary effect's parameters (377-400).
constexpr bool boxDestHost(int ref) noexcept { return (ref >= 1 && ref <= 51) || ref == 55 || (ref >= 356 && ref <= 400); }
int keyBoxDest(int reference) noexcept;  // key controller set destination (1-11 -> BoxDest; -1: not built)
extern const int16_t kBoxSpan[kBoxDests];

// ---- the part LFO ----
// One oscillator for the sound (measured: docs/acceptance.md (p)). Its destinations the core moves, by the reference's LFO
// destination number: 64 element level, 65 pitch, 66 cutoff, 67 resonance, 68 pan, 69 element LFO speed; a slot's depth
// moves each by partLfoDepth(destination, depth) x the wave, in raw steps added before the parameter's limits (cents for the pitch).
enum LfoDest : uint8_t { LfoLevel, LfoPitch, LfoCutoff, LfoResonance, LfoPan, LfoElfoSpeed, kLfoDests };
int lfoDest(int reference) noexcept;  // -1: not built
// The part LFO's destinations outside the engine: the insertion effects' parameters
constexpr bool lfoDestHost(int ref) noexcept { return (ref >= 0 && ref <= 23) || (ref >= 32 && ref <= 55); }
float partLfoHz(int speed) noexcept;  // cycles a second at a speed (0: no motion)
// Note length in beats (quarter notes) for the reference's tempo-sync list (5-24: 16th ... 4thX64; below 5 reads as 5).
float tempoNoteBeats(int raw) noexcept;
// The tempo-synced oscillator's rate, in cycles a beat (a quarter note): one cycle a note length of the reference's list
// (`plfo_tempo_speed` 5-24: 16th ... 4thX64; 11, the default, a quarter note). Verified on the reference at 120 BPM
// (values 5, 8, 11, 14, 17, and clamping below 5 to 16th).
float partLfoTempoRate(int raw) noexcept;
// Random speed multiplier drawn once per cycle when free-running with `plfo_random_speed` > 0 (depth 0..127):
// linear modulation 1 + u * depth / 127 with u in [-1, 1], clamped below at 0.05 so a cycle never stalls.
float partLfoRandomSpeedMul(int depth, uint32_t& state) noexcept;
constexpr double kPartLfoLag = 0.010;
// The LFO's envelope from its start (seconds), 0..1: nothing for the delay; the fade in a straight line in dB from -26 dB
// to full; the hold (127: for ever); the fade out a straight line in dB to -26 dB, then nothing. Times by partLfoTime.
float partLfoEnvelope(float seconds, float delay, float fadeIn, float hold, float fadeOut) noexcept;
float partLfoTime(int raw) noexcept;  // seconds of a delay, fade or hold time (0: none)  // seconds the oscillator starts after its note (measured 6-14 ms on four takes)
float partLfoDepth(int dest, int depth) noexcept;
// The wave at a phase (cycles from the start): bipolar waves within -1..1, triangle+ and saw up 0..1, saw down -1..0;
// the sample and hold waves one value a cycle (`seed` picks the sequence); the user wave its steps / 64
float partLfoWave(int wave, double phase, const int8_t* steps, int cycle, int slope, uint32_t seed) noexcept;

// ---- portamento ----
// Measured on the reference (docs/acceptance.md (w)), with its time tables fitted to the takes. A gliding note starts at the
// pitch of the sound's last note and moves to its own in a straight line in cents, in steps of kGlideTick seconds (one clock
// for the engine); the time picks a rate index (portamentoIndex), the index a rate (portamentoCentsPerSecond).
constexpr double kGlideTick = 440.0 / 44100.0;
// The rate index of a time 1-127 (time 0 does not glide), and, in the time modes (1 time 1, 3 time 2), of a glide over
// `cents`: the index whose rate is nearest the time's rate x cents / 1200 (so a glide takes about as long as an octave
// does in the rate modes).
int portamentoIndex(int time, int timeMode, double cents) noexcept;
double portamentoCentsPerSecond(int index) noexcept;

// Scaling pan depth (-64..+63; +63 acts as +64): raw pan steps shifted from key 60, added before clamp.
int scalingPanSteps(int depth, int key) noexcept;
// Part detune (-128..+127; +127 acts as +128): trunc(d * 50 / 128) cents.
float detuneCents(int raw) noexcept;
// Fine tune key follow scaling sensitivity (-64..+63; +63 acts as +64): scales the element's fine tune about key 60.
float fineKeyFollowCents(int fineRaw, int sens, int key) noexcept;
// Micro tuning (scale 0-212, root 0-11) at a key: cents off equal temperament (0 for equal temperament and
// user/library tables 13-212; scales 1-5 and 10-12 keep A4/key 69 at 0 cents).
float microTuningCents(int scale, int root, int key) noexcept;

}  // namespace laws
}  // namespace pcm
