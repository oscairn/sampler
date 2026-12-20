// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Parts of this file are derived from the sample-engine fork of sfizz (its element envelope, pitch
// envelope, filter design and one-pole, and the filter's sample-rate handling, re-implemented here
// sample for sample) and are also under its licence:
//   This code is part of the sfizz library and is licensed under a BSD 2-clause
//   license. You should have receive a LICENSE.md file along with the code.
//   If not, contact the sfizz maintainers at https://github.com/sfztools/sfizz
// (SPDX-License-Identifier: BSD-2-Clause for those parts; third_party/sfizz-laws/LICENSE.)
//
// The engine: element voices in pools of one plan each, four voices to a vector lane. A render
// walks the host's block in pieces that never cross a control step (every kSub frames from the
// block's start). At a control step each voice's envelopes advance in double precision to that
// frame (the fork's segment shapes, sample for sample: a straight line in amplitude for attacks and
// short releases, a straight line in dB for decays and releases); the per-sample loops then carry
// the amplitude as g = min(max(g m + a, lo), hi) from there, so a segment's shape is exact and only
// the step into the next segment waits for the next control step. Events act between pieces at
// their own frame. Positions are 32.32 fixed point, virtual (never wrapped): the scalar feeder maps
// each piece's tap window to a base pointer and stitches loop crossings into scratch, so the
// per-sample loops have no loop or end branches.
#include "pcore.h"
#include "laws.h"
#include "measured.h"
#include "vsimd.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#if defined(__SSE2__) || defined(_M_X64)
#include <xmmintrin.h>  // the MXCSR, scalar builds included
#endif
#ifdef _MSC_VER
#include <intrin.h>
#endif

namespace pcm {
using namespace pv;

namespace {

constexpr double kPi = 3.14159265358979323846;
constexpr float kBig = 1e30f;
// Output staging: a full-scale 16-bit sample at element level 127, part volume 127, pan centre plays
// at -9.43 dB per channel on the reference (mono and stereo samples alike; docs/acceptance.md (c))
constexpr double kStagingDb = -9.43;
constexpr double kMaxStep = 32.0;     // source frames per output frame: what the guard frames allow

#ifdef PCM_PROFILE
#define PCM_STAGE PV_NOINLINE
#else
#define PCM_STAGE PV_INLINE
#endif

struct FtzScope {  // flush denormals to zero while rendering
#if defined(__aarch64__) && !defined(_MSC_VER)
    uint64_t old;
    FtzScope() { __asm__ volatile("mrs %0, fpcr" : "=r"(old)); __asm__ volatile("msr fpcr, %0" ::"r"(old | (1ull << 24))); }
    ~FtzScope() { __asm__ volatile("msr fpcr, %0" ::"r"(old)); }
#elif defined(__SSE2__) || defined(_M_X64)
    unsigned old;
    FtzScope() { old = _mm_getcsr(); _mm_setcsr(old | 0x8040); }
    ~FtzScope() { _mm_setcsr(old); }
#endif
};

double besselI0(double x) { double s = 1, t = 1; for (int k = 1; k < 40; ++k) { t *= (x / (2 * k)) * (x / (2 * k)); s += t; } return s; }

// ---- control-rate vector helpers ----
PV_INLINE vf sinv(vf x) {  // |x| <= 1.6, error < 1e-7
    vf x2 = x * x;
    vf p = fma(x2, splat(-1.f / 39916800.f), splat(1.f / 362880.f));
    p = fma(p, x2, splat(-1.f / 5040.f)); p = fma(p, x2, splat(1.f / 120.f)); p = fma(p, x2, splat(-1.f / 6.f));
    return fma(p * x2, x, x);
}

}  // namespace

static_assert(2 * kFilters <= 64, "activePools_ bitmask holds all filter pools");
static inline int ctz64(uint64_t x) noexcept {
#ifdef _MSC_VER
    unsigned long idx; _BitScanForward64(&idx, x); return int(idx);
#else
    return __builtin_ctzll(x);
#endif
}

// ==== the plan ====================================================================================

inline bool isDualFilter(Filter f) noexcept {
    return f == Filter::DualBand || f == Filter::DualLow || f == Filter::DualHigh || f == Filter::DualNotch || f == Filter::LowBand;
}

Filter filterOf(int type) noexcept {
    switch (type) {
    case 0: return Filter::LowPass2;
    case 1: return Filter::LowLow;
    case 2: case 3: return Filter::LowPole;
    case 4: return Filter::LowHigh;
    case 5: return Filter::PoleHigh;
    case 6: return Filter::HighHigh;
    case 7: return Filter::High;
    case 8: return Filter::Band2;     // two band-pass sections in series at the cutoff
    case 10: return Filter::Band;
    case 11: return Filter::Band1;    // one band-pass section
    case 12: return Filter::Notch2;   // two notch (low + high) sections in series
    case 13: return Filter::Notch1;   // one notch (low + high) section
    case 14: return Filter::DualLow;  // two low-pass sections in parallel (second shifted by Distance)
    case 15: return Filter::DualHigh; // two high-pass sections in parallel (second shifted by Distance)
    case 16: return Filter::DualBand; // two band-pass sections in parallel (second shifted by Distance)
    case 17: return Filter::DualNotch; // two notch sections in series (second shifted by Distance)
    case 19: case 20: return Filter::LowBand; // low-pass and band-pass sections in parallel
    default: return Filter::Thru;     // types 9, 18 (bypass) and 21 (flat at filter level)
    }
}

Cost estimateCost(const PlanDesc& p) {
    // Measured with tools/cost/cg.sh (docs/cost.md): one element voice a 128-frame block, from 8 to 32
    // voices; the filtered plans while the filter envelope moves the cutoff (the costlier case).
    // [channels - 1][interp][filter]; the Hermite plans without the filter are derived, not measured.
    // (the kernel's figures measured with the 8-tap bank at 0.9.0; the Hermite figures as at 0.7.0, those of types 1, 2-3, 6, 7
    // and 10 by type 0's difference; type 8, two band sections in series like type 0's two low-pass sections, carries
    // type 0's figure; type 16, one band section, is costed at type 8's, an over-estimate)
    static const double kVoice[2][2][kFilters] = {
        {{5785, 9080, 9241, 8364, 9703, 9161, 9347, 8617, 9511, 9080, 9511, 8617, 9080, 8617, 9511, 9511, 9511, 9511},
         {7502, 10985, 11157, 10343, 11499, 10947, 10987, 10249, 11357, 10985, 11357, 10249, 10985, 10249, 11357, 11357, 11357, 11357}},
        {{6811, 12128, 12284, 10882, 12793, 11767, 12337, 10783, 12667, 12128, 12667, 10783, 12128, 10783, 12667, 12667, 12667, 12667},
         {8826, 13879, 14109, 12663, 14415, 13385, 13815, 12455, 14309, 13879, 14309, 12455, 13879, 12455, 14309, 14309, 14309, 14309}}};
    return {kVoice[p.channels == 2][p.interp == Interp::Sinc][int(p.filter)], 192};
}

// ==== compile =====================================================================================

bool compile(const SoundData& d, const SampleView* views, Compiled& out, char* error, size_t cap) {
    auto fail = [&](const char* fmt, unsigned a, unsigned b) { if (error && cap) std::snprintf(error, cap, fmt, a, b); out.loaded = false; return false; };
    out.loaded = false;
    // a drum kit's elements are drum keys, one per key (docs/sound-format.md, "Drum kits"); waveform-backed keys
    // expand in expand() as if struck at MIDI note 60 (C3) and play their regions like any element
    if (d.elements > kMaxElements && !d.part[PartDrumKit]) return fail("a sound with more than 32 elements: playback is not built", unsigned(d.elements), 0);
    out.kit = d.part[PartDrumKit] != 0;
    out.regions = d.regions;
    for (uint32_t e = 0; e < d.elements; ++e) {
        out.element[e] = d.element[e];
        // the part's offsets move each element's value before anything else does (measured: docs/acceptance.md (r))
        int16_t* v = out.element[e].v;
        v[FilCutoff] = int16_t(std::max(0, std::min(1023, v[FilCutoff] + 8 * d.part[PartCutoffOffset])));
        v[FilResonance] = int16_t(std::max(0, std::min(127, v[FilResonance] + 2 * d.part[PartResonanceOffset])));
        v[FilEgDepth] = int16_t(std::max(-64, std::min(63, v[FilEgDepth] + 2 * d.part[PartFegDepthOffset])));
    }
    out.bendUp = float(d.part[PartBendUp]);
    out.bendDown = float(d.part[PartBendDown]);
    out.detuneCents = laws::detuneCents(d.part[PartDetune]);
    out.tuningScale = uint8_t(std::max(0, std::min(212, int(d.part[PartTuningScale]))));
    out.tuningRoot = uint8_t(std::max(0, std::min(11, int(d.part[PartTuningRoot]))));
    out.velDepth = d.part[PartVelDepth]; out.velOffset = d.part[PartVelOffset];
    out.splitOutputs = d.part[PartSplitOutputs] != 0;
    out.multi = d.part[PartKeyAssign] != 0;
    out.mono = d.part[PartMono] != 0;
    out.portaTime = uint8_t(d.part[PartPortamento]);
    out.portaFull = d.part[PartPortamentoMode] != 0;
    out.portaTimeMode = uint8_t(d.part[PartPortamentoTimeMode]);
    out.elementPanSw = d.part[PartElementPanSw] != 0;
    // the controller boxes the core moves (the others are reported by notCovered)
    out.boxes = 0;
    for (int k = 0; k < kMaxBoxes; ++k) {
        const int16_t* b = d.part + boxPartParam(k);
        const int dest = laws::boxDest(b[1]), curve = laws::boxCurve(b[4], b[5], b[6], b[7]);
        const bool src = (b[0] >= 0 && b[0] <= 4) || (b[0] >= 6 && b[0] <= 17);  // controllers, ribbon, knobs, switches
        if (dest < 0 || curve < 0 || !src || b[2] == 0) continue;
        out.box[out.boxes++] = {uint8_t(k), uint8_t(b[0]), uint8_t(dest), uint8_t(curve), b[2] == 127 ? 128.f : float(b[2]), b[3] ? 512.f : 1024.f};
    }
    // key controller sets 1-4 (driven by per-key polyphonic aftertouch; same curve/ratio/polarity law as boxes)
    out.keyBoxes = 0;
    for (int k = 0; k < kMaxKeyBoxes; ++k) {
        const int16_t* b = d.part + keyBoxPartParam(k);
        const int dest = laws::keyBoxDest(b[0]), curve = laws::boxCurve(b[3], b[4], b[5], b[6]);
        if (dest < 0 || curve < 0 || b[1] == 0) continue;
        out.keyBox[out.keyBoxes++] = {uint8_t(k), uint8_t(dest), uint8_t(curve), b[1] == 127 ? 128.f : float(b[1]), b[2] ? 512.f : 1024.f};
    }
    out.select = false;
    for (uint32_t e = 0; e < d.elements; ++e) out.select |= d.element[e].v[TriggerMode] == 1 || d.element[e].v[TriggerMode] >= 3;
    out.elfoBoxes = out.partPitchBox = out.panBox = out.elfoSpeedBox = out.elfoFilterBox = out.portaBox = out.monoBox = false;
    // the part LFO's slots on the destinations the core moves (the others are reported by notCovered)
    Compiled::Lfo& lf = out.lfo;
    lf = Compiled::Lfo{};
    for (uint32_t b = 0; b < out.boxes; ++b) {
        const uint8_t dst = out.box[b].dest;
        out.elfoBoxes |= dst == laws::BoxElfoPitch || dst == laws::BoxElfoAmp;
        out.partPitchBox |= dst == laws::BoxPartPitch;
        out.panBox |= dst == laws::BoxPan;
        out.elfoSpeedBox |= dst == laws::BoxElfoSpeed;
        out.elfoFilterBox |= dst == laws::BoxElfoFilter;
        out.portaBox |= dst == laws::BoxPortaTime;
        out.monoBox |= dst == laws::BoxMonoPoly;
        if (dst == laws::BoxLfoDepth1) lf.boxMask |= 1u;
        else if (dst == laws::BoxLfoDepth2) lf.boxMask |= 2u;
        else if (dst == laws::BoxLfoDepth3) lf.boxMask |= 4u;
        lf.speedBox |= dst == laws::BoxLfoSpeed;
    }
    for (uint32_t b = 0; b < out.keyBoxes; ++b) {
        const uint8_t dst = out.keyBox[b].dest;
        out.elfoBoxes |= dst == laws::BoxElfoPitch || dst == laws::BoxElfoAmp;
        out.partPitchBox |= dst == laws::BoxPartPitch;
        out.panBox |= dst == laws::BoxPan;
        out.elfoSpeedBox |= dst == laws::BoxElfoSpeed;
        out.elfoFilterBox |= dst == laws::BoxElfoFilter;
    }
    const bool sync = d.part[PartLfoTempoSync] != 0;
    const float hz = sync ? 0.0f : laws::partLfoHz(d.part[PartLfoSpeed]);
    lf.syncRate = sync ? laws::partLfoTempoRate(d.part[PartLfoTempoSpeed]) : 0.0f;
    lf.rawSpeed = uint8_t(d.part[PartLfoSpeed]);
    for (int k = 0; k < 3; ++k) {
        const int dest = laws::lfoDest(d.part[PartLfoDst1 + 2 * k]), depth = d.part[PartLfoDepth1 + 2 * k];
        lf.rawDepth[k] = uint8_t(depth);
        if (dest < 0 || (depth == 0 && !(lf.boxMask >> k & 1))) continue;
        lf.slot[lf.slots] = uint8_t(k); lf.dest[lf.slots] = uint8_t(dest); lf.depth[lf.slots] = laws::partLfoDepth(dest, depth); ++lf.slots;
    }
    lf.wave = uint8_t(d.part[PartLfoWave]); lf.reset = uint8_t(d.part[PartLfoKeyOnReset]);
    lf.randomSpeed = uint8_t(d.part[PartLfoRandomSpeed]);
    static const uint8_t kCycles[7] = {2, 3, 4, 6, 8, 12, 16};
    lf.cycle = kCycles[d.part[PartLfoUserCycle]]; lf.slope = uint8_t(d.part[PartLfoUserSlope]);
    for (int k = 0; k < 16; ++k) lf.step[k] = int8_t(d.part[PartLfoUserStep1 + k]);
    static const float kStartPhase[6] = {0.0f, 0.25f, 1.0f / 3.0f, 0.5f, 2.0f / 3.0f, 0.75f};
    lf.hz = hz; lf.phase = kStartPhase[d.part[PartLfoPhase]];
    lf.delay = laws::partLfoTime(d.part[PartLfoDelay]); lf.fadeIn = laws::partLfoTime(d.part[PartLfoFadeIn]);
    lf.hold = d.part[PartLfoHold] >= 127 ? -1.0f : laws::partLfoTime(d.part[PartLfoHold]); lf.fadeOut = laws::partLfoTime(d.part[PartLfoFadeOut]);
    double worst = 0;
    for (uint32_t i = 0; i < d.regions; ++i) {
        const Region& r = d.region[i];
        SampleView v = views[i];
        if (!v.data || !v.frames || (v.channels != 1 && v.channels != 2) || !(v.rate > 0))
            return fail("region %u: sample %u is missing or empty", i, r.sample);
        if (r.loop && (r.loopEnd > v.frames || r.loopStart >= r.loopEnd))
            return fail("region %u: the loop lies outside its sample of %u frames", i, v.frames);
        if (!v.head || v.head > v.frames) v.head = v.frames;
        v.looped = r.loop != 0; v.loopStart = r.loopStart; v.loopEnd = r.loopEnd;
        v.loopStreams = v.looped && v.loopEnd > v.head && !v.loop;
        // every frame it plays: in data, a kept loop body or the stream
        const bool all = v.head == v.frames || (v.looped && !v.loopStreams && v.loopStart <= v.head);
        if (!all && !v.stream) return fail("region %u: frames from %u on are neither loaded nor streamed", i, v.head);
        out.region[i] = r;
        out.sample[i] = v;
        const int type = d.element[r.element].v[FilType];
        out.plan[i] = {v.channels, Interp::Sinc, filterOf(type)};
    }
    // the costliest note: every region it starts
    for (int key = 0; key < 128; ++key)
        for (int vel = 1; vel < 128; vel += 6) {
            double c = 0;
            for (uint32_t i = 0; i < d.regions; ++i) {
                const Region& r = d.region[i];
                if (key >= r.loKey && key <= r.hiKey && vel >= r.loVel && vel <= r.hiVel) c += estimateCost(out.plan[i]).voiceBlock;
            }
            worst = std::max(worst, c);
        }
    out.noteCost = worst;
    out.loaded = true;
    return true;
}

// The element's velocity cross fade (K55): a straight line in amplitude from 0 at the widened edge to 1 at the
// element's limit (vel_lo, vel_hi; not the key banks' velocity splits inside the waveform, which stay hard). The
// regions already reach the widened limits (the expansion, or the converter in v0); no fade, no gain.
static inline float velXfadeGain(int vel, int lo, int hi, int fade) {
    if (fade <= 0) return 1.0f;
    if (vel < lo - fade || vel > hi + fade) return 0.0f;
    if (vel < lo) return float(vel - (lo - fade)) / float(fade);
    if (vel > hi) return float(hi + fade - vel) / float(fade);
    return 1.0f;
}

bool keySounds(const Compiled& s, int key, int velocity) {
    if (!s.loaded) return false;
    velocity = laws::velocityFrom2048(laws::partVelocity2048(velocity, s.velDepth, s.velOffset));  // as noteOn
    for (uint32_t i = 0; i < s.regions; ++i) {
        const Region& r = s.region[i];
        if (key >= r.loKey && key <= r.hiKey && velocity >= r.loVel && velocity <= r.hiVel) return true;
    }
    return false;
}

// ==== envelopes (control side, double precision) =================================================

namespace {

double toDb(double gain, double floorDb = laws::kFloorDb) { return gain > 0.0 ? std::max(20.0 * std::log10(gain), floorDb) : floorDb; }
double levelDb(int32_t level, double floorDb = laws::kFloorDb) { return toDb(laws::levelGain(level), floorDb); }

// The fork's ElementEnvelope::enter
void ampEnter(AmpEnv& e, AmpEnv::Stage stage, double sr, const ModelConfig& m) {
    e.stage = stage;
    e.ramp = false;
    switch (stage) {
    case AmpEnv::Attack: {
        e.ramp = true;
        e.target = laws::levelGain(e.attackLevel);
        const double seconds = double(laws::attackSeconds(e.attackTime)) * laws::attackDurationFactor(e.initialLevel, e.attackLevel) * double(m.attackScale);
        const double distance = e.target - e.gain;
        e.step = seconds > 0.0 ? distance / (seconds * sr) : distance;
        if (e.step == 0.0) e.step = 1e-12;  // equal levels: the attack ends at once
        break;
    }
    case AmpEnv::Release:
        if (e.releaseOverride <= 0.0 && e.releaseTime < 32) {
            e.ramp = true;
            e.target = 0.0;
            const double samples = laws::releaseRampSeconds(e.releaseTime) * double(m.releaseScale) * sr;
            e.step = samples >= 1.0 ? -1.0 / samples : -e.gain;
            if (e.step == 0.0) e.step = -1e-12;
            break;
        }
        [[fallthrough]];
    case AmpEnv::Decay1:
    case AmpEnv::Decay2: {
        const bool release = stage == AmpEnv::Release;
        const int32_t index = release ? e.releaseTime : stage == AmpEnv::Decay1 ? e.decay1Time : e.decay2Time;
        const double per60 = release ? (e.releaseOverride > 0.0 ? e.releaseOverride : laws::releaseSecondsPer60dB(index) * double(m.releaseScale))
                                     : laws::decaySecondsPer60dB(index) * double(m.decayScale);
        const double floor = release ? double(m.releaseEndDb) : double(m.ampFloorDb);  // the full-scale segment's span
        e.target = release ? floor : levelDb(stage == AmpEnv::Decay1 ? e.decay1Level : e.decay2Level, double(m.ampFloorDb));
        // (a release reads its level down to its own end, below the decays' floor: a release entered again from
        // under the floor must not climb back to it, or re-entries every few blocks would hold the voice for ever)
        e.db = release ? (e.gain > 0.0 ? std::max(20.0 * std::log10(e.gain), double(m.releaseEndDb)) : double(m.releaseEndDb)) : toDb(e.gain, double(m.ampFloorDb));
        // a segment takes the full-scale segment's time; a release entered again keeps the index's rate from
        // where it stands (measured: a half damper element's release when the pedal moves, docs/acceptance.md (g))
        const double span = release && e.again ? std::max(1e-9, e.db - floor) : -floor;
        const double samples = std::max(1.0, per60 * (span / 60.0) * sr);
        if (e.gain <= 0.0 && e.target > e.db) e.gain = std::pow(10.0, e.db / 20.0);  // from level 0 a rise starts at the floor
        e.step = (e.target - e.db) / samples;
        e.ratio = std::pow(10.0, e.step / 20.0);
        e.ratio16 = std::pow(10.0, e.step * kSub / 20.0);
        break;
    }
    case AmpEnv::Sustain:
        if (e.gain <= 0.0) e.stage = AmpEnv::Done;  // held at level 0: nothing more can sound
        break;
    case AmpEnv::Fade:
        e.ramp = true;
        break;
    case AmpEnv::Done:
        e.gain = 0.0;
        break;
    }
}

// Brings the envelope to include sample `to` (the engine clock), segment ends included.
void ampAdvance(AmpEnv& e, int64_t to, double sr, const ModelConfig& m) {
    int64_t steps = to - e.last;
    if (steps <= 0) return;
    e.last = to;
    while (steps > 0) {
        switch (e.stage) {
        case AmpEnv::Attack:
        case AmpEnv::Fade:
        case AmpEnv::Release:
            if (e.ramp || e.stage != AmpEnv::Release) {
                // straight line in amplitude: how many samples to the target
                const double left = (e.target - e.gain) / e.step;  // > 0 while short of it
                if (double(steps) < left) { e.gain += e.step * double(steps); return; }
                const int64_t used = std::max<int64_t>(1, int64_t(std::ceil(left)));
                steps -= std::min(steps, used);
                e.gain = e.target;
                ampEnter(e, e.stage == AmpEnv::Attack ? AmpEnv::Decay1 : AmpEnv::Done, sr, m);
                if (e.stage == AmpEnv::Done) return;
                continue;
            }
            [[fallthrough]];
        case AmpEnv::Decay1:
        case AmpEnv::Decay2: {
            // a segment at its target already (equal levels: step 0) ends after one sample, as the fork's
            const double left = e.step != 0.0 ? (e.target - e.db) / e.step : 0.0;
            if (double(steps) < left) {
                e.db += e.step * double(steps);
                e.gain *= steps == kSub ? e.ratio16 : std::pow(e.ratio, double(steps));
                return;
            }
            const int64_t used = std::max<int64_t>(1, int64_t(std::ceil(left)));
            steps -= std::min(steps, used);
            e.db = e.target;
            e.gain = e.db <= double(m.ampFloorDb) ? 0.0 : std::pow(10.0, e.db / 20.0);
            ampEnter(e, e.stage == AmpEnv::Release ? AmpEnv::Done : e.stage == AmpEnv::Decay1 ? AmpEnv::Decay2 : AmpEnv::Sustain, sr, m);
            if (e.stage == AmpEnv::Done || e.stage == AmpEnv::Sustain) return;
            continue;
        }
        default:
            return;
        }
    }
}

// The per-sample chain's parameters from the envelope's state.
void ampFields(const AmpEnv& e, float* f[], int i) {
    float g = float(e.gain), m = 1, a = 0, lo = -kBig, hi = kBig;
    switch (e.stage) {
    case AmpEnv::Attack: case AmpEnv::Fade:
        a = float(e.step);
        if (e.step >= 0) hi = float(e.target); else lo = float(e.target);
        break;
    case AmpEnv::Release:
        if (e.ramp) { a = float(e.step); lo = 0; break; }
        [[fallthrough]];
    case AmpEnv::Decay1: case AmpEnv::Decay2: {
        m = float(e.ratio);
        const float t = float(std::pow(10.0, e.target / 20.0));
        if (e.step >= 0) { hi = t; lo = 0; } else lo = t;
        break;
    }
    case AmpEnv::Done: g = 0; break;
    default: break;
    }
    f[0][i] = g; f[1][i] = m; f[2][i] = a; f[3][i] = lo; f[4][i] = hi;
}

// ---- the pitch and filter envelopes: the fork's ElementPitchEnvelope ----
void centsEnter(CentsEnv& e, CentsEnv::Stage stage, double sr) {
    e.stage = stage;
    if (stage == CentsEnv::Sustain || stage == CentsEnv::Done) { e.step = 0; e.left = 0; return; }
    const int k = int(stage);  // Hold, Attack, Decay1, Decay2 are 0..3; Release 5 -> 4
    const int at = stage == CentsEnv::Release ? 4 : k;
    double seconds = stage == CentsEnv::Hold ? laws::pitchHoldSeconds(e.time[0]) : 1.5 * laws::decaySecondsPer60dB(e.time[at]);
    if (stage == CentsEnv::Release && e.filter) seconds *= laws::filterReleaseFactor(e.time[4]);
    e.left = std::max<int64_t>(1, std::llround(seconds * sr));
    e.target = e.level[at];
    e.step = (e.target - e.cents) / double(e.left);
}
// Brings the envelope to include sample `to`; returns the cents there.
float centsAdvance(CentsEnv& e, int64_t to, double sr) {
    int64_t steps = to - e.last;
    if (steps > 0) {
        e.last = to;
        while (steps > 0 && e.moving()) {
            if (steps < e.left) { e.cents += e.step * double(steps); e.left -= steps; break; }
            steps -= e.left;
            e.cents = e.target;  // a segment's last sample is its target
            const CentsEnv::Stage next = e.stage == CentsEnv::Hold ? CentsEnv::Attack : e.stage == CentsEnv::Attack ? CentsEnv::Decay1
                                       : e.stage == CentsEnv::Decay1 ? CentsEnv::Decay2 : e.stage == CentsEnv::Decay2 ? CentsEnv::Sustain : CentsEnv::Done;
            centsEnter(e, next, sr);
        }
    }
    return float(e.cents);
}
void centsStart(CentsEnv& e, double sr) {
    e.cents = e.level[0];  // the hold level (the hold segment's target is the same level)
    centsEnter(e, e.time[0] > 0 ? CentsEnv::Hold : CentsEnv::Attack, sr);
}

// ==== the kernels ===================================================================================

struct Herm {
    static constexpr int H = 1, A = 2;
    static PV_INLINE vf curve(vf xm1, vf x0, vf x1, vf x2, vf f) {
        vf c1 = splat(0.5f) * (x1 - xm1);
        vf c2 = fma(splat(2.f), x1, fma(splat(-2.5f), x0, xm1)) - splat(0.5f) * x2;
        vf c3 = fma(splat(0.5f), x2 - xm1, splat(1.5f) * (x0 - x1));
        return fma(fma(fma(c3, f, c2), f, c1), f, x0);
    }
    template <int C> static PV_INLINE void at(const float* const* b, vp pos, const int32_t*, vf* o) {
        alignas(16) int32_t ix[W];
        pidx(pos, ix);
        const vf fr = pfrac(pos);
#if !PV_SCALAR
        vf r[C][4];
        for (int j = 0; j < 4; ++j) {
            const float* p = b[j] + (ix[j] - 1) * C;
            if constexpr (C == 1) r[0][j] = ld4(p); else ld4x2(p, r[0][j], r[1][j]);
        }
        for (int c = 0; c < C; ++c) { transpose(r[c][0], r[c][1], r[c][2], r[c][3]); o[c] = curve(r[c][0], r[c][1], r[c][2], r[c][3], fr); }
#else
        const float* p = b[0] + (ix[0] - 1) * C;
        for (int c = 0; c < C; ++c) o[c] = curve(splat(p[c]), splat(p[C + c]), splat(p[2 * C + c]), splat(p[3 * C + c]), fr);
#endif
    }
};

// 8-tap Kaiser-windowed sinc from the bank (kSinc), 64 phases with linear interpolation between them
// (docs/design.md: the reference's response shape, and the rows a voice touches fit the first-level cache).
struct Sinc {
    static constexpr int N = kTaps, H = N / 2 - 1, A = N / 2;
    template <int C> static PV_INLINE void at(const float* const* b, vp pos, const int32_t* kernel, vf* o) {
        alignas(16) int32_t ix[W], row[W];
        pidx(pos, ix);
        vf u;
        prow<kPhaseBits>(pos, N, row, u);
        for (int j = 0; j < W; ++j) row[j] += kernel[j];  // each voice's kernel row (the top fraction bits) and the rest of the fraction
#if !PV_SCALAR
        alignas(16) float up[4];
        store(up, u);
        vf acc[C][4];
        for (int j = 0; j < 4; ++j) {
            const float* r = kSinc + row[j];
            const float* p = b[j] + (ix[j] - H) * C;
            const vf uj = splat(up[j]);
            vf a0 = splat(0.f), a1 = splat(0.f);
            for (int k = 0; k < N; k += 4) {
                const vf c0 = load(r + k), cf = fma(uj, load(r + N + k) - c0, c0);
                if constexpr (C == 1) a0 = fma(ld4(p + k), cf, a0);
                else { vf l, rr; ld4x2(p + 2 * k, l, rr); a0 = fma(l, cf, a0); a1 = fma(rr, cf, a1); }
            }
            acc[0][j] = a0; if constexpr (C == 2) acc[1][j] = a1;
        }
        for (int c = 0; c < C; ++c) o[c] = hsum4(acc[c][0], acc[c][1], acc[c][2], acc[c][3]);
#else
        const float* r = kSinc + row[0];
        const float* p = b[0] + (ix[0] - H) * C;
        for (int c = 0; c < C; ++c) {
            float a = 0;
            for (int k = 0; k < N; ++k) a += p[k * C + c] * (r[k] + u.v * (r[N + k] - r[k]));
            o[c] = {a};
        }
#endif
    }
};

struct Lane {
    Pool* p; int o;
    PV_INLINE vf operator()(int k) const { return load(&p->f[k][o]); }
    PV_INLINE void set(int k, vf x) const { store(&p->f[k][o], x); }
};

// Designs a section for the lane's cutoffs at this rate into the fields from B (CINV: the first, HINV: the
// second): the fork's ElementFilter::design with its pin(), the coefficients of its runDirect loop. The cutoff
// is C0 + CENTS (O: + or - OFS) cents from 440 Hz, at most the sections' 7290 Hz (T, type 3's section: TOPC);
// the damping the voice's (U: 1).
template <int B = CINV, int O = 0, bool U = false, bool T = false>
PV_INLINE void design(const Lane& l, const FilterRate& fr) {
    const vf one = splat(1.f);
    vf raw = l(C0) + l(CENTS);
    if constexpr (O > 0) raw = raw + l(OFS);
    if constexpr (O < 0) raw = raw - l(OFS);
    const vf cents = vmin(raw, l(TOPC));
    const vf h = exp2v(cents * splat(1.f / 1200.f)) * splat(440.f);
    vf th = h * splat(float(2 * kPi / laws::kReferenceRate));
    vf a0 = sinv(th * splat(0.5f));
    vf f = a0 + a0;  // 2 sin(pi h / 44100)
    // the damping limit (laws::dampingLimit): 2, falling by 0.0104 a cutoff index past index 816,
    // the index linear in cents between the measured knots
    vf lim = splat(2.f);
    if (any(splat(laws::kDampingKnotCents[0]) < cents)) {
        vf steps = splat(0.f);
        for (int k = 0; k + 1 < laws::kDampingKnots; ++k) {
            const float c0 = laws::kDampingKnotCents[k], w = 1.0f / (laws::kDampingKnotCents[k + 1] - c0);
            steps = steps + vmin(vmax((cents - splat(c0)) * splat(w), splat(0.f)), one);
        }
        lim = vmax(one, splat(2.f) - steps * splat(8 * 0.0104f));
    }
    vf d = U ? one : vmin(l(DAMP), lim);
    vf g, c1, c2;
    if (fr.allpass) {
        vf ph = th * splat(float(1.0 / fr.ratio));
        vf a1 = sinv(th * splat(0.5f) + ph), bb = sinv(ph - th * splat(0.5f));
        vf idet = one / (a0 * splat(fr.pin2[1]) - a1 * splat(fr.pin2[0]));
        c1 = (bb * splat(fr.pin2[1]) - a1 * splat(fr.pin2[2])) * idet;
        c2 = (a0 * splat(fr.pin2[2]) - bb * splat(fr.pin2[0])) * idet;
        g = c2;
    } else {
        g = c1 = c2 = splat(0.f);  // a unit delay: the plain 44.1 kHz section
    }
    vf k = one / (one - g);
    vf cs = fma(k, f, fma(k * k * f, g, fma(d * g, k, d)));
    vf inv = one / fma(k * k * f * f, g, fma(d * g * k, f, one));
    l.set(B, inv); l.set(B + 1, cs * inv); l.set(B + 2, k * inv); l.set(B + 3, k * f); l.set(B + 4, k); l.set(B + 5, k * f * g);
    l.set(B + 6, c1); l.set(B + 7, c2);
    if (fr.allpass) { l.set(B + 8, c1 * (one - c2)); l.set(B + 9, one - c2 * c2); }
    else { l.set(B + 8, one); l.set(B + 9, splat(0.f)); }
}

// The sections' coefficients (both alike for type 0), and one section's step: the fork's directRun
// (high, band and low from the delayed values, then the allpass states), on the caller's locals.
struct Coefs {
    vf inv, ci, ki, kf, k, kfg, c1, c2, c1m, c2m;
    explicit PV_INLINE Coefs(const Lane& l, int b = CINV)
        : inv(l(b)), ci(l(b + 1)), ki(l(b + 2)), kf(l(b + 3)), k(l(b + 4)), kfg(l(b + 5)), c1(l(b + 6)), c2(l(b + 7)), c1m(l(b + 8)), c2m(l(b + 9)) {}
};
PV_INLINE vf section(const Coefs& q, vf x, vf& low1, vf& low2, vf& band1, vf& band2) {
    const vf high = q.inv * x - q.ci * band1 - q.ki * low1;
    const vf band = fma(q.kf, high, q.k * band1);
    const vf low = fma(q.kfg, band, fma(q.kf, band1, q.k * low1));
    const vf n1 = fma(q.c1m, low, low2 - q.c1 * low1);
    low2 = q.c2m * low - q.c2 * low1; low1 = n1;
    const vf m1 = fma(q.c1m, band, band2 - q.c1 * band1);
    band2 = q.c2m * band - q.c2 * band1; band1 = m1;
    return low;
}
// The same section's high-pass output (types 4 and 5: the fixed section, damping 1)
PV_INLINE vf highSection(const Coefs& q, vf x, vf& low1, vf& low2, vf& band1, vf& band2) {
    const vf high = q.inv * x - q.ci * band1 - q.ki * low1;
    const vf band = fma(q.kf, high, q.k * band1);
    const vf low = fma(q.kfg, band, fma(q.kf, band1, q.k * low1));
    const vf n1 = fma(q.c1m, low, low2 - q.c1 * low1);
    low2 = q.c2m * low - q.c2 * low1; low1 = n1;
    const vf m1 = fma(q.c1m, band, band2 - q.c1 * band1);
    band2 = q.c2m * band - q.c2 * band1; band1 = m1;
    return high;
}
// The same section's band-pass output (types 8 and 16): the state-variable filter's band tap
// (band = kf x + (k - kf d) ... the middle output), the fork's design's band output. The same states
// as section(): band1/band2 are the section's band delays, low1/low2 its low delays.
PV_INLINE vf bandSection(const Coefs& q, vf x, vf& low1, vf& low2, vf& band1, vf& band2) {
    const vf high = q.inv * x - q.ci * band1 - q.ki * low1;
    const vf band = fma(q.kf, high, q.k * band1);
    const vf low = fma(q.kfg, band, fma(q.kf, band1, q.k * low1));
    const vf n1 = fma(q.c1m, low, low2 - q.c1 * low1);
    low2 = q.c2m * low - q.c2 * low1; low1 = n1;
    const vf m1 = fma(q.c1m, band, band2 - q.c1 * band1);
    band2 = q.c2m * band - q.c2 * band1; band1 = m1;
    return band;
}
// The same section's notch (band-reject) output (types 12, 13, 17): low + high.
PV_INLINE vf notchSection(const Coefs& q, vf x, vf& low1, vf& low2, vf& band1, vf& band2) {
    const vf high = q.inv * x - q.ci * band1 - q.ki * low1;
    const vf band = fma(q.kf, high, q.k * band1);
    const vf low = fma(q.kfg, band, fma(q.kf, band1, q.k * low1));
    const vf n1 = fma(q.c1m, low, low2 - q.c1 * low1);
    low2 = q.c2m * low - q.c2 * low1; low1 = n1;
    const vf m1 = fma(q.c1m, band, band2 - q.c1 * band1);
    band2 = q.c2m * band - q.c2 * band1; band1 = m1;
    return low + high;
}
// The one-pole low-pass (type 5): y = (f x + (1 - f) y') inv, y' the reference-rate delay of y (the
// fork's designOnePole and run); its coefficients sit in the section's k (1 - f) inv and kf (f inv)
PV_INLINE vf pole(const Coefs& q, vf x, vf& low1, vf& low2) {
    const vf low = fma(q.k, low1, q.kf * x);
    const vf n1 = fma(q.c1m, low, low2 - q.c1 * low1);
    low2 = q.c2m * low - q.c2 * low1; low1 = n1;
    return low;
}

// The one-pole's coefficients for the lane's cutoffs into the fields from B (the fork's designOnePole)
template <int B = CINV> PV_INLINE void designPole(const Lane& l, const FilterRate& fr) {
    const vf one = splat(1.f);
    const vf cents = vmin(l(C0) + l(CENTS), l(TOPC));
    const vf h = exp2v(cents * splat(1.f / 1200.f)) * splat(440.f);
    vf th = h * splat(float(2 * kPi / laws::kReferenceRate));
    vf a0 = sinv(th * splat(0.5f));
    vf f = vmin(one, a0 + a0);
    vf g, c1, c2;
    if (fr.allpass) {
        vf ph = th * splat(float(1.0 / fr.ratio));
        vf a1 = sinv(th * splat(0.5f) + ph), bb = sinv(ph - th * splat(0.5f));
        vf idet = one / (a0 * splat(fr.pin2[1]) - a1 * splat(fr.pin2[0]));
        c1 = (bb * splat(fr.pin2[1]) - a1 * splat(fr.pin2[2])) * idet;
        c2 = (a0 * splat(fr.pin2[2]) - bb * splat(fr.pin2[0])) * idet;
        g = c2;
    } else {
        g = c1 = c2 = splat(0.f);
    }
    vf inv = one / (one - (one - f) * g);
    l.set(B + 4, (one - f) * inv); l.set(B + 3, f * inv);
    l.set(B + 6, c1); l.set(B + 7, c2);
    if (fr.allpass) { l.set(B + 8, c1 * (one - c2)); l.set(B + 9, one - c2 * c2); }
    else { l.set(B + 8, one); l.set(B + 9, splat(0.f)); }
}

// A lane's two designed sections for the plans that design both (the cutoff moved; the others design the first)
PV_NOINLINE void designBoth(Filter f, const Lane& l, const FilterRate& fr) {
    switch (f) {
    case Filter::LowLow: design(l, fr); design<HINV, 0, true>(l, fr); break;
    case Filter::LowPole: design<CINV, 1, false, true>(l, fr); designPole<HINV>(l, fr); break;
    case Filter::DualBand: case Filter::DualLow: case Filter::DualHigh: case Filter::DualNotch: case Filter::LowBand:
        design(l, fr); design<HINV, 1>(l, fr); break;
    default: design<CINV, 1, true>(l, fr); design<HINV, -1, true>(l, fr); break;  // Band
    }
}

// The fixed high-pass section of types 4 and 5 for one voice (the fork's design at damping 1, in the
// same float arithmetic as design()), into the H fields
void designHigh(Pool& p, uint32_t i, float hz, const FilterRate& fr, double topHz = laws::kTopHz) {
    const double h = std::min<double>(hz, topHz);
    const float th = float(h * 2 * kPi / laws::kReferenceRate);
    const float a0 = std::sin(th * 0.5f), f = a0 + a0, d = std::min(1.0f, laws::dampingLimit(h));
    float g = 0, c1 = 0, c2 = 0;
    if (fr.allpass) {
        const float ph = th * float(1.0 / fr.ratio);
        const float a1 = std::sin(th * 0.5f + ph), bb = std::sin(ph - th * 0.5f);
        const float idet = 1.0f / (a0 * fr.pin2[1] - a1 * fr.pin2[0]);
        c1 = (bb * fr.pin2[1] - a1 * fr.pin2[2]) * idet;
        c2 = (a0 * fr.pin2[2] - bb * fr.pin2[0]) * idet;
        g = c2;
    }
    const float k = 1.0f / (1.0f - g);
    const float cs = k * f + k * k * f * g + d * g * k + d;
    const float inv = 1.0f / (1.0f + k * k * f * f * g + d * g * k * f);
    p.f[HINV][i] = inv; p.f[HCI][i] = cs * inv; p.f[HKI][i] = k * inv; p.f[HKF][i] = k * f; p.f[HK][i] = k; p.f[HKFG][i] = k * f * g;
    p.f[HC1][i] = c1; p.f[HC2][i] = c2;
    p.f[HC1M][i] = fr.allpass ? c1 * (1.0f - c2) : 1.0f; p.f[HC2M][i] = fr.allpass ? 1.0f - c2 * c2 : 0.0f;
}

}  // namespace

// ==== the engine ====================================================================================

// A voice no longer reads its stream: the I/O thread may take it back (the Stream rules). The audio thread records the
// change (Scratch::streamWake); the caller posts the I/O thread's wake once a block.
static void dropStream(Scratch& sc, VoiceScalar& v) {
    if (v.stream) {
        v.stream->state.store(Stream::Released, std::memory_order_release);
        sc.streamWake.store(true, std::memory_order_relaxed);
    }
    v.stream = nullptr;
}

struct Kernel {
    // One piece of n frames (n <= kSub) for the voices of a pool, added into accL/accR; routed (R), a lane mixes into
    // its own buffers and each of its voices is added into its output bus (sc.outL/outR) from there.
    template <int C, class I, int K, bool R>
    static void run(Pool& p, Scratch& sc, int n, vf* accL, vf* accR) {
        const int lanes = int(p.n + W - 1) / W;
        vf own[2][R ? kSub : 1];
        vf* const mixL = R ? own[0] : accL;
        vf* const mixR = R ? own[1] : accR;
        for (int ln = 0; ln < lanes; ++ln) {
            const int o = ln * W;
            const float* base[W];
            feedLane<C, I>(p, o, n, sc, base);
            vf buf[C][kSub];
            fetchLane<C, I>(p, o, n, base, buf);
            if constexpr (R) for (int s = 0; s < n; ++s) mixL[s] = mixR[s] = splat(0.f);
            if constexpr (K != 0) {  // and the mix; the element EQ only in lanes that use it
                bool eq = false;
                for (int j = 0; j < W && o + j < int(p.n); ++j) eq |= p.v[o + j].eq;
                if (eq) filterLane<C, K, true>(p, o, n, buf, mixL, mixR);
                else filterLane<C, K, false>(p, o, n, buf, mixL, mixR);
            } else {
                bool eq = false;
                for (int j = 0; j < W && o + j < int(p.n); ++j) eq |= p.v[o + j].eq;
                if (eq) mixEqLane<C>(p, o, n, buf, mixL, mixR);
                else mixLane<C>(p, o, n, buf, mixL, mixR);
            }
            if constexpr (R) {
                alignas(16) float x[2][kSub][W];
                for (int s = 0; s < n; ++s) { store(x[0][s], mixL[s]); store(x[1][s], mixR[s]); }
                for (int j = 0; j < W && o + j < int(p.n); ++j) {
                    float* const L = sc.outL[p.v[o + j].bus]; float* const Rt = sc.outR[p.v[o + j].bus];
                    for (int s = 0; s < n; ++s) { L[s] += x[0][s][j]; Rt[s] += x[1][s][j]; }
                }
            }
        }
    }
    // each voice's base pointer for this piece's taps (idle lanes read zeros)
    template <int C, class I> static PCM_STAGE void feedLane(Pool& p, int o, int n, Scratch& sc, const float** base) {
        static const float zeros[(Sinc::N + 4) * 2] = {};
        for (int j = 0; j < W; ++j) {
            const int i = o + j;
            if (i < int(p.n)) base[j] = feed<C>(sc, p, i, n, I::H, I::A, sc.win[j]);
            else { base[j] = zeros + (Sinc::N / 2 + 1) * C; p.pos[i] = p.step[i] = p.dstep[i] = 0; }
        }
    }
    // the interpolated source, per sample, the pitch ramped per sample
    // the interpolated source times the amplitude envelope, per sample: g = min(max(g m + a, lo), hi);
    // the pitch ramped per sample while it moves
    template <int C, class I> static PCM_STAGE void fetchLane(Pool& p, int o, int n, const float* const* base, vf (*buf)[kSub]) {
        const Lane l{&p, o};
        vf g = l(G); const vf m = l(M), a = l(A), lo = l(LO), hi = l(HI);
        vp pos = pload(&p.pos[o]), stp = pload(&p.step[o]);
        bool ramp = false;
        for (int j = 0; j < W; ++j) ramp |= p.dstep[o + j] != 0;
        if (ramp) {
            const vp ds = pload(&p.dstep[o]);
            for (int s = 0; s < n; ++s) {
                vf out[C];
                I::template at<C>(base, pos, &p.kernel[o], out);
                g = vmin(vmax(fma(g, m, a), lo), hi);
                for (int c = 0; c < C; ++c) buf[c][s] = out[c] * g;
                stp = stp + ds; pos = pos + stp;
            }
            pstore(&p.step[o], stp);
        } else {
            for (int s = 0; s < n; ++s) {
                vf out[C];
                I::template at<C>(base, pos, &p.kernel[o], out);
                g = vmin(vmax(fma(g, m, a), lo), hi);
                for (int c = 0; c < C; ++c) buf[c][s] = out[c] * g;
                pos = pos + stp;
            }
        }
        pstore(&p.pos[o], pos);
        l.set(G, g);
    }
    // the two sections in series, each channel's states in locals, then into the mix with its gain
    // ramp (a mono voice's one channel to both sides)
    // K: the filter (int(Filter): 1 type 0, 2 types 4 and 10 (Band runs it), 3 type 5, 4 type 1, 5 types 2 and 3,
    // 6 type 6, 7 type 7, 9 type 8 (Band2), 10 type 16 (Band2X2: the same twice the amplitude))
    template <int K> static PV_INLINE vf chain(const Coefs& q, const Coefs& h, vf x, vf& a1, vf& a2, vf& a3, vf& a4, vf& b1, vf& b2, vf& b3, vf& b4) {
        if constexpr (K == 1) return section(q, section(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        else if constexpr (K == 2) return highSection(h, section(q, x, a1, a2, a3, a4), b1, b2, b3, b4);  // also Band (8)
        else if constexpr (K == 3) return highSection(h, pole(q, x, a1, a2), b1, b2, b3, b4);
        else if constexpr (K == 4) return section(h, section(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        else if constexpr (K == 5) return pole(h, section(q, x, a1, a2, a3, a4), b1, b2);
        else if constexpr (K == 6) return highSection(q, highSection(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        // types 8 and 16 (fitted to data/measurements/filter-types-2026-12-05b, docs/acceptance.md (t2)): type 8 is
        // two identical band sections in series at the cutoff (both designed alike, as type 0's); type 16 is two in
        // parallel at the cutoff, one band section at twice the amplitude (+6 dB)
        else if constexpr (K == 9) return bandSection(q, bandSection(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        else if constexpr (K == 10) return bandSection(q, x, a1, a2, a3, a4) + bandSection(h, x, b1, b2, b3, b4);
        else if constexpr (K == 11) return bandSection(q, x, a1, a2, a3, a4);
        else if constexpr (K == 12) return notchSection(q, notchSection(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        else if constexpr (K == 13) return notchSection(q, x, a1, a2, a3, a4);
        else if constexpr (K == 14) return section(q, x, a1, a2, a3, a4) + section(h, x, b1, b2, b3, b4);
        else if constexpr (K == 15) return highSection(q, x, a1, a2, a3, a4) + highSection(h, x, b1, b2, b3, b4);
        else if constexpr (K == 16) return notchSection(h, notchSection(q, x, a1, a2, a3, a4), b1, b2, b3, b4);
        else if constexpr (K == 17) return section(q, x, a1, a2, a3, a4) + bandSection(h, x, b1, b2, b3, b4);
        else return highSection(q, x, a1, a2, a3, a4);
    }
    // the element EQ's biquad (transposed direct form II): y = b0 x + s1; s1 = b1 x - a1 y + s2; s2 = b2 x - a2 y
    struct Eq { vf b0, b1, b2, a1, a2; };
    static PV_INLINE vf eqStep(const Eq& e, vf x, vf& s1, vf& s2) {
        const vf y = fma(e.b0, x, s1);
        s1 = fma(e.b1, x, s2) - e.a1 * y;
        s2 = e.b2 * x - e.a2 * y;
        return y;
    }
    template <int C, int K, bool E> static PCM_STAGE void filterLane(Pool& p, int o, int n, vf (*buf)[kSub], vf* accL, vf* accR) {
        const Lane l{&p, o};
        constexpr bool kSameCoefs = K == 1 || K == 6 || K == 7 || K == 9 || K == 11 || K == 12 || K == 13;
        const Coefs q(l), h(l, kSameCoefs ? CINV : HINV);
        Eq eq{};
        if constexpr (E) eq = {l(EB0), l(EB1), l(EB2), l(EA1), l(EA2)};
        for (int c = 0; c < C; ++c) {
            vf a1 = l(st(0, c, 0)), a2 = l(st(0, c, 1)), a3 = l(st(0, c, 2)), a4 = l(st(0, c, 3));
            vf b1 = l(st(1, c, 0)), b2 = l(st(1, c, 1)), b3 = l(st(1, c, 2)), b4 = l(st(1, c, 3));
            vf e1 = splat(0.f), e2 = splat(0.f);
            if constexpr (E) { e1 = l(ES0 + 2 * c); e2 = l(ES0 + 2 * c + 1); }
            const vf* x = buf[c];
            if constexpr (C == 1) {
                vf gl = l(GL), gr = l(GR); const vf dgl = l(DGL), dgr = l(DGR);
                for (int s = 0; s < n; ++s) {
                    vf y = chain<K>(q, h, x[s], a1, a2, a3, a4, b1, b2, b3, b4);
                    if constexpr (E) y = eqStep(eq, y, e1, e2);
                    gl = gl + dgl; gr = gr + dgr;
                    accL[s] = fma(y, gl, accL[s]); accR[s] = fma(y, gr, accR[s]);
                }
                l.set(GL, gl); l.set(GR, gr);
            } else {
                vf g = l(c ? GR : GL); const vf dg = l(c ? DGR : DGL);
                vf* acc = c ? accR : accL;
                for (int s = 0; s < n; ++s) {
                    vf y = chain<K>(q, h, x[s], a1, a2, a3, a4, b1, b2, b3, b4);
                    if constexpr (E) y = eqStep(eq, y, e1, e2);
                    g = g + dg;
                    acc[s] = fma(y, g, acc[s]);
                }
                l.set(c ? GR : GL, g);
            }
            l.set(st(0, c, 0), a1); l.set(st(0, c, 1), a2); l.set(st(0, c, 2), a3); l.set(st(0, c, 3), a4);
            l.set(st(1, c, 0), b1); l.set(st(1, c, 1), b2); l.set(st(1, c, 2), b3); l.set(st(1, c, 3), b4);
            if constexpr (E) { l.set(ES0 + 2 * c, e1); l.set(ES0 + 2 * c + 1, e2); }
        }
    }
    template <int C> static PCM_STAGE void mixLane(Pool& p, int o, int n, vf (*buf)[kSub], vf* accL, vf* accR) {
        Lane l{&p, o};
        vf gl = l(GL), gr = l(GR); const vf dgl = l(DGL), dgr = l(DGR);
        for (int s = 0; s < n; ++s) {
            gl = gl + dgl; gr = gr + dgr;
            accL[s] = fma(buf[0][s], gl, accL[s]); accR[s] = fma(buf[C - 1][s], gr, accR[s]);
        }
        l.set(GL, gl); l.set(GR, gr);
    }
    template <int C> static PCM_STAGE void mixEqLane(Pool& p, int o, int n, vf (*buf)[kSub], vf* accL, vf* accR) {
        const Lane l{&p, o};
        const Eq eq{l(EB0), l(EB1), l(EB2), l(EA1), l(EA2)};
        for (int c = 0; c < C; ++c) {
            vf e1 = l(ES0 + 2 * c), e2 = l(ES0 + 2 * c + 1);
            const vf* x = buf[c];
            if constexpr (C == 1) {
                vf gl = l(GL), gr = l(GR); const vf dgl = l(DGL), dgr = l(DGR);
                for (int s = 0; s < n; ++s) {
                    const vf y = eqStep(eq, x[s], e1, e2);
                    gl = gl + dgl; gr = gr + dgr;
                    accL[s] = fma(y, gl, accL[s]); accR[s] = fma(y, gr, accR[s]);
                }
                l.set(GL, gl); l.set(GR, gr);
            } else {
                vf g = l(c ? GR : GL); const vf dg = l(c ? DGR : DGL);
                vf* acc = c ? accR : accL;
                for (int s = 0; s < n; ++s) {
                    const vf y = eqStep(eq, x[s], e1, e2);
                    g = g + dg;
                    acc[s] = fma(y, g, acc[s]);
                }
                l.set(c ? GR : GL, g);
            }
            l.set(ES0 + 2 * c, e1); l.set(ES0 + 2 * c + 1, e2);
        }
    }

    // A voice's tap window for n frames, converted to float once (each frame serves every output
    // frame whose taps reach it): a base pointer b with b[v * C] the source frame of virtual frame v
    // over [first - H, last + A]. One span of the region's audio (cached: seg, segLo, segHi) serves
    // most pieces; the rest are gathered span by span (gather()).
    template <int C> static const float* feed(Scratch& sc, Pool& p, int i, int n, int H, int A, float* win) {
        VoiceScalar& v = p.v[i];
        int64_t p0 = p.pos[i];
        const int64_t s0 = p.step[i], d = p.dstep[i];
        if (v.loop && (p0 >> 32) > (int64_t(1) << 30)) {  // keep virtual positions within int32, at least 64 frames into the loop
            const int64_t L = v.src->loopEnd - v.src->loopStart, k = ((p0 >> 32) - v.src->loopStart - 64) / L;
            p0 -= (k * L) << 32; p.pos[i] = p0; v.shift += k * L;
            v.segLo -= k * L; v.segHi -= k * L; v.seg += k * L * C;
        }
        const int64_t last = p0 + int64_t(n - 1) * s0 + d * int64_t(n - 1) * n / 2;
        const int64_t lo = (p0 >> 32) - H, hi = (last >> 32) + A;
        const int count = int(hi - lo + 1);
        if (!v.loop && (p0 >> 32) >= v.src->frames) v.ended = true;  // past the end: the reads stay in the zero guard
        if (lo >= v.segLo && hi < v.segHi) { convert(v.seg + lo * C, win, count * C); return win - lo * C; }
        gather<C>(sc, v, lo, hi, s0, win);
        return win - lo * C;
    }
    // Frames [lo, hi] span by span; the span holding hi becomes the cached one.
    template <int C> static PV_NOINLINE void gather(Scratch& sc, VoiceScalar& v, int64_t lo, int64_t hi, int64_t step, float* win) {
        static const int16_t zeros[kGuardPost * 2 + kOverread] = {};
        for (int64_t x = lo; x <= hi;) {
            const int16_t* at = nullptr;
            int64_t k = span<C>(sc, v, x, lo, step, at);
            if (k < 1) { at = zeros; k = kGuardPost; v.starve = v.starve ? v.starve : 1; v.dirty = true; }  // not handed over (cannot happen: the margin)
            k = std::min(k, hi - x + 1);
            convertExact(at, win + (x - lo) * C, int(k) * C);
            x += k;
        }
    }
    // Virtual frame x on (the piece's reads start at lo): where it is and how many frames follow it there
    // (fewer than 1: not handed over yet). Caches the span; a stream's only up to kStreamMargin frames
    // before what is handed over, so a piece reading closer comes back here to look again.
    template <int C> static int64_t span(Scratch& sc, VoiceScalar& v, int64_t x, int64_t lo, int64_t step, const int16_t*& at) {
        const SampleView& s = *v.src;
        const int64_t head = s.head, ls = s.loopStart, le = s.loopEnd;
        const bool body = s.looped && !s.loopStreams;
        int64_t k, hiEnd;
        if (body && x >= ls) {  // the kept loop body (in data or its own buffer): one pass
            if (v.stream && lo >= ls) dropStream(sc, v);  // no frame before the loop is read again: no more I/O
            const int64_t r = ls + (x - ls) % (le - ls);
            at = (s.loop ? s.loop - ls * C : s.data) + r * C;
            k = hiEnd = le - r;
        } else if (const int64_t resident = body ? std::min(head, ls) : head == s.frames ? head + kGuardPost : head; x < resident) {
            at = s.data + x * C;
            k = hiEnd = resident - x;
        } else {  // the stream: up to what is handed over (and the kept loop's start)
            Stream* st = v.stream;
            if (!st) return 0;
            const int64_t f = x + v.shift - head;
            const int64_t streamEnd = body ? ls : s.looped ? INT64_MAX : int64_t(s.frames) + kGuardPost;
            int64_t end = std::min(st->written.load(std::memory_order_acquire) + head - v.shift, streamEnd);
            st->consumed.store(std::max<int64_t>(0, lo + v.shift - head), std::memory_order_release);
            sc.streamWake.store(true, std::memory_order_relaxed);
            st->speed.store(float(step) * (1.0f / 4294967296.0f), std::memory_order_relaxed);
            if (end < streamEnd && end - lo < 2 * kStreamMargin && st->await && st->offline.load(std::memory_order_relaxed)) {
                st->await(*st, lo + v.shift - head + 2 * kStreamMargin);  // offline: wait for the I/O thread (bounded) instead of shedding
                end = std::min(st->written.load(std::memory_order_acquire) + head - v.shift, streamEnd);
            }
            if (end < streamEnd && end - lo < kStreamMargin && !v.starve) { v.starve = 1; v.dirty = true; }  // late: shed at the next control step
            const int64_t o = f % kStreamFrames;
            at = st->ring + o * C;
            k = std::min<int64_t>(kStreamFrames - o, end - x);
            // comes back at a 1,024-frame boundary (to hand back what it read) or kStreamMargin before the end
            hiEnd = std::min(k, end < streamEnd ? end - kStreamMargin - x : k);
            hiEnd = std::min(hiEnd, 1024 - f % 1024);
        }
        v.seg = at - x * C; v.segLo = x; v.segHi = x + std::max<int64_t>(0, hiEnd);
        return k;
    }
    static PV_INLINE void convertExact(const int16_t* src, float* dst, int count) {
        int k = 0;
#if !PV_SCALAR
        for (; k + 4 <= count; k += 4) storeu(dst + k, ld4(src + k));
#endif
        for (; k < count; ++k) dst[k] = float(src[k]);
    }
    // int16 to float, four at a time (may read and write up to three values past `count`: every buffer has
    // kOverread values after it, and a cached stream span ends kStreamMargin frames before what is handed over)
    static PV_INLINE void convert(const int16_t* src, float* dst, int count) {
#if PV_SCALAR
        for (int k = 0; k < count; ++k) dst[k] = float(src[k]);
#else
        for (int k = 0; k < count; k += 4) storeu(dst + k, ld4(src + k));
#endif
    }
};

namespace {
using RunFn = void (*)(Pool&, Scratch&, int, vf*, vf*);
template <int C, class I, int K, bool R> void runOf(Pool& p, Scratch& s, int n, vf* l, vf* r) { Kernel::run<C, I, K, R>(p, s, n, l, r); }
// [routed][channels - 1][interp][filter]
#define PCM_FILTERS(C, I, R) {runOf<C, I, 0, R>, runOf<C, I, 1, R>, runOf<C, I, 2, R>, runOf<C, I, 3, R>, runOf<C, I, 4, R>, runOf<C, I, 5, R>, \
                             runOf<C, I, 6, R>, runOf<C, I, 7, R>, runOf<C, I, 2, R>, runOf<C, I, 9, R>, runOf<C, I, 10, R>, runOf<C, I, 11, R>, \
                             runOf<C, I, 12, R>, runOf<C, I, 13, R>, runOf<C, I, 14, R>, runOf<C, I, 15, R>, runOf<C, I, 16, R>, runOf<C, I, 17, R>}
#define PCM_KERNELS(R) {{PCM_FILTERS(1, Herm, R), PCM_FILTERS(1, Sinc, R)}, {PCM_FILTERS(2, Herm, R), PCM_FILTERS(2, Sinc, R)}}
const RunFn kKernels[2][2][2][kFilters] = {PCM_KERNELS(false), PCM_KERNELS(true)};
#undef PCM_KERNELS
#undef PCM_FILTERS
}  // namespace

// Tap i of kernel k's row ph: the Kaiser-windowed sinc at the kernel's cutoff, each row scaled to sum to 1
// (no gain ripple across the phases; the 1.0 kernel's row 0 is the identity).
double kernelTap(int k, int ph, int i) {
    const double cut = kernelCut(k);
    auto at = [&](int j) {
        const double x = double(ph) / kPhases + kTaps / 2 - 1 - j, u = x / (kTaps / 2);
        const double w = std::fabs(u) >= 1 ? 0 : besselI0(kKernelBeta * std::sqrt(1 - u * u)) / besselI0(kKernelBeta);
        const double cx = cut * x;
        return (cx == 0 ? 1 : cx == std::floor(cx) ? 0 : std::sin(kPi * cx) / (kPi * cx)) * w;  // exact zeros: the 1.0 kernel's row 0 is the identity
    };
    double sum = 0;
    for (int j = 0; j < kTaps; ++j) sum += at(j);
    return at(i) / sum;
}

Core::Core() {
    for (auto& e : elements_) e = true;
    for (uint32_t s = 0; s < kMaxSounds; ++s) {
        gain_[s] = panL_[s] = panR_[s] = 1;
        for (int k = 0; k < kControls; ++k) control_[s][k] = k >= 8 && k <= 15 ? 512.0f / 1023.0f : 0.0f;  // knobs at the reference's default
        for (int k = 0; k < kOffsets; ++k) offset_[s][k] = 0;
        for (int k = 0; k < kPartOffsets; ++k) partOffset_[s][k] = 0;
        lfoSpeedMul_[s] = 1.0f; lfoRand_[s] = 0x9e3779b9u ^ s;
    }
    for (int k = 0; k < 2 * kFilters; ++k) {
        Pool& p = pool_[k];
        p.plan = {uint8_t(k / kFilters + 1), Interp::Sinc, Filter(k % kFilters)};
        std::memset(p.f, 0, sizeof p.f);
        for (uint32_t i = 0; i < kPoolVoices; ++i) { p.f[C0][i] = p.f[CENTS][i] = 0; p.f[DAMP][i] = 2; p.f[EB0][i] = 1; p.pos[i] = p.step[i] = p.dstep[i] = 0; }
        for (auto& x : p.kernel) x = 0;
    }
    prepare(48000);
}

void Core::prepare(double sr) {
    sr_ = sr > 0 ? sr : 48000;
    reset();
    for (auto& s : sound_) s = nullptr;
    // the fork's ElementFilter::setSampleRate
    const double r = sr_ / laws::kReferenceRate, whole = std::round(r);
    rate_.ratio = r;
    rate_.allpass = std::fabs(r - whole) > 1e-9 || whole < 1.0;
    const int delay = rate_.allpass ? std::max(0, int(std::floor(r)) - 2) : int(whole);
    rate_.covered = r >= 1.0 && (rate_.allpass ? delay == 0 : whole == 1.0);
    if (!rate_.covered || r < 1.0) rate_.allpass = false;  // shortcut: other rates play the plain 44.1 kHz sections
    const double theta = 2.0 * kPi * 18000.0 / laws::kReferenceRate, phi = theta / r, alpha = (theta - 2.0 * phi) / 2.0;
    rate_.pin2[0] = float(std::sin(phi + alpha)); rate_.pin2[1] = float(std::sin(2.0 * phi + alpha)); rate_.pin2[2] = float(-std::sin(alpha));
}

void Core::install(uint32_t s, const Compiled* c) {
    if (s >= kMaxSounds) return;
    for (uint32_t v = 0; v < kMaxVoices; ++v) if (slot_[v].on && slot_[v].sound == s) kill(v);
    sound_[s] = c && c->loaded ? c : nullptr;
    lfoStart_[s] = -1;  // the part LFO starts with the next note
    lfoBeat_[s] = 0;
    lfoPhase_[s] = 0; lfoClock_[s] = -1; lfoSpeedMul_[s] = 1.0f;
    altSide_[s] = altOffSide_[s] = 0;  // the alternate pans start over
    monoNote_[s] = 0;   // the mono part has no sounding note now
    glideFrom_[s] = -1; // nothing to glide from
    for (auto& g : cycle_[s]) g = 0;
    draw_[s] = 0x2545f491u;
}

// The voice's output bus: its sound's, or with the sound's elements on, the element's connection 1 or 2 when the sound
// splits its outputs
uint8_t Core::busOf(const VoiceScalar& v) const {
    const Compiled* s = sound_[v.sound];
    const int conn = s && s->splitOutputs && v.element && elements_[v.sound] ? v.element[ElementConnection] : 0;
    return conn == 1 || conn == 2 ? uint8_t(conn) : bus_[v.sound];
}

void Core::route(uint32_t s, uint32_t bus, bool elements) {
    if (s >= kMaxSounds || bus >= kOutputs || (bus_[s] == bus && elements_[s] == elements)) return;
    bus_[s] = uint8_t(bus); elements_[s] = elements;
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].sound == s) p.v[i].bus = busOf(p.v[i]);
}

void Core::setGain(uint32_t s, float gain, float pan) {
    if (s >= kMaxSounds) return;
    gain_[s] = gain;
    panL_[s] = pan > 0 ? 1 - pan : 1;
    panR_[s] = pan < 0 ? 1 + pan : 1;
    for (auto& p : pool_)
        for (uint32_t i = 0; i < p.n; ++i)
            if (p.v[i].sound == s) {
                p.v[i].soundGain = gain; p.v[i].soundPanL = panL_[s]; p.v[i].soundPanR = panR_[s]; p.v[i].dirty = true;
                if (p.v[i].releasing) p.v[i].quiet = quietLevel(p, i);
            }
}

Pool& Core::poolOf(const PlanDesc& d) { return pool_[(d.channels == 2 ? kFilters : 0) + int(d.filter)]; }

void Core::noteOn(uint32_t voice, uint32_t sound, int channel, int key, float velocity) {
    if (voice >= kMaxVoices) { skippedNotes_.fetch_add(1, std::memory_order_relaxed); return; }  // no slot: the note is refused
    if (sound >= kMaxSounds) return;
    kill(voice);
    const Compiled* s = sound_[sound];
    if (!s) return;
    const int played = std::max(1, std::min(127, int(std::lround(velocity * 127.0f))));
    // the part's velocity sensitivity: what every law and the velocity limits see (measured)
    const int32_t vel2048 = laws::partVelocity2048(played, s->velDepth, s->velOffset);
    noteOn_(voice, sound, channel, key, laws::velocityFrom2048(vel2048), vel2048, false);
}

// A note-on once the velocity laws are read (noteOn, and the mono restart): the slot, the part LFO's
// reset, the mono cut, the element selection and the regions.
void Core::noteOn_(uint32_t voice, uint32_t sound, int channel, int key, int vel, int32_t vel2048, bool restart) {
    const Compiled* s = sound_[sound];
    Slot& sl = slot_[voice];
    sl = Slot{};
    sl.startBeat = beat_;
    sl.sound = uint8_t(sound);
    sl.key = uint8_t(key); sl.vel = uint8_t(vel); sl.vel2048 = int16_t(vel2048); sl.channel = uint8_t(channel & 15);
    sl.model = model_[sound];  // latch the sound's model for this note's lifetime
    sl.serial = ++noteSerial_;
    // the part LFO (measured): reset off, one oscillator from the sound's first note on; first on, one oscillator started
    // again at a note while no other key of the sound is down; each on, every note its own from its start (the voice's)
    if (s->lfo.slots && s->lfo.reset != 1) {
        bool held = false;
        for (uint32_t k = 0; k < kMaxVoices; ++k) held |= k != voice && slot_[k].on && slot_[k].sound == sound && !slot_[k].keyUp;
        if (s->lfo.reset == 2 ? !held : lfoStart_[sound] < 0) {
            lfoStart_[sound] = clock_; lfoBeat_[sound] = beat_;
            lfoPhase_[sound] = s->lfo.phase; lfoClock_[sound] = -1;
            lfoSpeedMul_[sound] = s->lfo.randomSpeed && s->lfo.syncRate == 0.0f ? laws::partLfoRandomSpeedMul(s->lfo.randomSpeed, lfoRand_[sound]) : 1.0f;
        }
    } else if (s->lfo.slots && s->lfo.reset == 1) {
        sl.lfoPhase = s->lfo.phase; sl.lfoClock = -1;
        sl.lfoRand = uint32_t(clock_) * 2654435761u ^ uint32_t(voice + 1) * 2246822519u ^ sound;
        sl.lfoSpeedMul = s->lfo.randomSpeed && s->lfo.syncRate == 0.0f ? laws::partLfoRandomSpeedMul(s->lfo.randomSpeed, sl.lfoRand) : 1.0f;
    }
    int otherNotesHeld = 0;
    for (uint32_t k = 0; k < kMaxVoices; ++k)
        if (k != voice && slot_[k].on && slot_[k].sound == sound && !slot_[k].keyUp) ++otherNotesHeld;
    const bool monoMode = isMono_(*s, sound, channel);
    if (monoMode) {
        // mono mode (the fork's law, measured there: K54, xa1): the note cuts the sound's other notes' element
        // voices (the 6 ms off time), and the newest held key starts again when the sounding note ends
        const uint32_t cut = uint32_t(0.006 * sr_ + 0.5);
        for (uint32_t k = 0; k < kMaxVoices; ++k)
            if (k != voice && slot_[k].on && slot_[k].sound == sound) {
                choke(k, cut);
                // a key still held: the slot stays on, silent, for the restart (a key already up is releasing: it ends)
                if (!slot_[k].keyUp) { slot_[k].monoHeld = true; slot_[k].on = true; }
            }
        monoNote_[sound] = uint8_t(voice + 1);
    }
    // portamento (measured, docs/acceptance.md (w)): from the sound's last note's key, full-time or (fingered) while another
    // key of the sound is down; rate 2 and time 2 start at most an octave away; time 0 does not glide
    int porta = s->portaTime;
    if (s->portaBox || offsetOn_[sound])
        porta = std::max(0, std::min(127, porta + noteOnSteps(*s, nullptr, sound, channel, laws::BoxPortaTime)));
    if (porta && glideFrom_[sound] >= 0 && (s->portaFull || otherNotesHeld > 0 || restart)) {
        float d = glideFrom_[sound] - 100.0f * float(key);
        if (s->portaTimeMode >= 2) d = std::max(-1200.0f, std::min(1200.0f, d));
        sl.glide = d;
        sl.glideStep = float(laws::portamentoCentsPerSecond(laws::portamentoIndex(porta, s->portaTimeMode, d)) * double(sl.model.glideTickSeconds));
    }
    glideFrom_[sound] = 100.0f * float(key);
    // a legato note (a mono part's note while another key is held, and a held key started again) counts itself
    // a kit's keys are one per key and element selection does not apply: every region its key and velocity reach plays;
    // the element mask is 32 bits, so a kit (elements past 31) must not shift it by its element index
    const uint32_t plays = (s->select && !s->kit) ? selectElements(*s, sound, key, vel, otherNotesHeld + (restart ? 1 : 0)) : ~0u;
    // alternate pan depth (measured, docs/acceptance.md (v)): the sound's side for this note, the parameter's sign the
    // first note after the sound is installed or reset, flipped at every note-on (a note-off does not flip it)
    sl.altSide = altSide_[sound];
    altSide_[sound] ^= 1u;
    if (s->kit) {
        // drum kit: alternate-group choke (1..127) and per-key single assign fade earlier notes on the same
        // sound along the measured 25 ms/60 dB line (chokeRelease)
        const int16_t* kev = nullptr;
        for (uint32_t i = 0; i < s->regions; ++i) {
            const Region& r = s->region[i];
            if (key >= r.loKey && key <= r.hiKey && vel >= r.loVel && vel <= r.hiVel) { kev = s->element[r.element].v; break; }
        }
        if (kev) {
            const uint8_t ag = uint8_t(kev[AlternateGroup]);
            const bool single = kev[KeyAssign] == 0 || !s->multi;
            sl.altGroup = ag;
            sl.rcvNoteOff = kev[ReceiveNoteOff] != 0;
            if (ag || single) {
                for (uint32_t k = 0; k < kMaxVoices; ++k) {
                    Slot& o = slot_[k];
                    if (k == voice || !o.on || o.choked || o.sound != sound) continue;
                    if ((ag && o.altGroup == ag) || (single && o.key == key)) {
                        o.choked = true;
                        chokeRelease(k);
                    }
                }
            }
        }
    }
    for (uint32_t i = 0; i < s->regions; ++i) {
        const Region& r = s->region[i];
        if (key < r.loKey || key > r.hiKey || vel < r.loVel || vel > r.hiVel || (!s->kit && !(plays >> r.element & 1))) continue;
        if (sl.layers >= kMaxLayers) { skippedNotes_.fetch_add(1, std::memory_order_relaxed); continue; }  // the note's layer limit
        const int16_t* ev = s->element[r.element].v;
        if (ev[TriggerMode] == 2) { sl.keyOff = true; continue; }  // sounds from the key's release
        // a key-on delay holds the layer back (note length at the host tempo when tempo sync is on, else time length)
        int64_t delay = 0;
        if (ev[KeyOnDelayNote]) {
            delay = std::llround(double(laws::tempoNoteBeats(ev[KeyOnDelayNote])) * (60.0 / tempo_) * sr_);
        } else {
            const int kod = std::max(0, std::min(127, int(ev[KeyOnDelay]) + noteOnSteps(*s, ev, sound, channel, laws::BoxKeyOnDelay)));
            if (kod) delay = std::llround(laws::keyOnDelaySeconds(kod) * sr_);
        }
        if (delay > 0) {
            if (sl.layers + sl.pending < kMaxLayers) { sl.pendRegion[sl.pending] = uint16_t(i); sl.pendAt[sl.pending] = clock_ + delay; ++sl.pending; }
            continue;
        }
        startLayer(voice, *s, i, key, vel, vel2048, channel, sl.altSide);
    }
    if (sl.pending) ++pendingSlots_;
    sl.on = sl.layers > 0 || sl.keyOff || sl.pending;
}

void Core::stealLayer_(Pool& p) {
    const int pk = int(&p - pool_);
    uint32_t best = 0;
    int bestTier = 4;
    float bestGain = 1e30f;
    int64_t bestStart = INT64_MAX;
    uint16_t bestId = 0xffffu;
    for (uint32_t i = 0; i < p.n; ++i) {
        const VoiceScalar& v = p.v[i];
        const int tier = v.amp.stage == AmpEnv::Done ? 0 : v.amp.stage == AmpEnv::Fade ? 1 : v.releasing ? 2 : 3;
        const float g = p.f[G][i] * v.level * v.volume;
        const bool better = tier < bestTier ||
            (tier == bestTier && (g < bestGain ||
                (g == bestGain && (v.start < bestStart || (v.start == bestStart && v.id < bestId)))));
        if (better) { best = i; bestTier = tier; bestGain = g; bestStart = v.start; bestId = v.id; }
    }
    const VoiceScalar& v = p.v[best];
    // Smooth 16-frame fade-out tail so evicting a sounding layer does not click.
    if (!v.fresh && !v.ended && v.seg && v.bus < kOutputs) {
        const int64_t x = p.pos[best] >> 32;
        if (x >= v.segLo && x < v.segHi) {
            const float env = p.f[G][best];
            const float sl = p.plan.channels == 2 ? float(v.seg[x * 2]) : float(v.seg[x]);
            const float sr = p.plan.channels == 2 ? float(v.seg[x * 2 + 1]) : sl;
            const float curL = sl * env * p.f[GL][best];
            const float curR = sr * env * p.f[GR][best];
            if (curL != 0.0f || curR != 0.0f) {
                for (int s = 0; s < kSub; ++s) {
                    const float w = float(kSub - s - 1) * (1.0f / float(kSub));
                    stealBuf_[v.bus][0][s] += curL * w;
                    stealBuf_[v.bus][1][s] += curR * w;
                }
                if (!stealLeft_) ++live_;  // keeps the silent fast-path identical to baseline (0 extra rest instructions)
                stealLeft_ = kSub;
            }
        }
    }
    Slot& sl = slot_[v.slot];
    for (int q = 0; q < sl.layers; ++q)
        if (sl.pool[q] == pk && sl.id[q] == v.id) {
            sl.pool[q] = sl.pool[sl.layers - 1]; sl.id[q] = sl.id[sl.layers - 1]; --sl.layers;
            break;
        }
    if (!sl.layers && !sl.pending && !sl.monoHeld) sl.on = false;
    free_(p, best);
    skippedNotes_.fetch_add(1, std::memory_order_relaxed);
}

void Core::startLayer(uint32_t voice, const Compiled& s, uint32_t ri, int key, int vel, int32_t vel2048, int channel, int altSide) {
    const Region& r = s.region[ri];
    const SampleView& sv = s.sample[ri];
    Pool& p = poolOf(s.plan[ri]);
    if (p.n >= kPoolVoices) stealLayer_(p);
    Stream* stream = nullptr;
    if (sv.stream && !(stream = takeStream())) { streamSheds_.fetch_add(1, std::memory_order_relaxed); return; }  // every stream taken
    const int16_t* e = s.element[r.element].v;
    const uint32_t i = p.n++;
    ++live_;
    activePools_ |= uint64_t(1) << (&p - pool_);
    VoiceScalar& v = p.v[i];
    v = VoiceScalar{};
    Slot& sl = slot_[voice];
    v.id = nextId_++; if (!nextId_) nextId_ = 1;
    sl.pool[sl.layers] = uint8_t(&p - pool_); sl.id[sl.layers] = v.id; ++sl.layers;
    v.slot = uint8_t(voice); v.sound = sl.sound; v.channel = uint8_t(channel & 15); v.key = uint8_t(key);
    v.element = e;  // (set again with the filter below)
    v.bus = busOf(v);
    v.start = clock_;
    // the region's audio: the cached span starts as data (feed() finds the rest)
    v.src = &sv; v.loop = sv.looped;
    v.seg = sv.data; v.segLo = -int64_t(kGuardPre); v.segHi = sv.head == sv.frames && !sv.looped ? int64_t(sv.frames) + kGuardPost : std::min<int64_t>(sv.head, sv.looped ? sv.loopStart : sv.head);
    if (stream) {
        v.stream = stream;
        stream->source = sv.stream; stream->channels = sv.channels;
        stream->state.store(Stream::Active, std::memory_order_release);
        scratch_.streamWake.store(true, std::memory_order_relaxed);
    }
    // pitch: the fork's float arithmetic (keytrack 100 cents, the region's tune and transpose)
    // (pitch key follow: the centre note at its pitch, every key from it at the measured cents a key)
    const float pitchKey = e[PitchKeyFollow] == 96 ? 100.0f * (float(key) - float(r.root))
        : 100.0f * float(e[PitchKeyFollowCenter] - r.root) + laws::pitchKeyFollowCents(e[PitchKeyFollow]) * float(key - e[PitchKeyFollowCenter]);
    const float cents = pitchKey + float(r.tune) / 100.0f + 100.0f * float(r.transpose) + laws::pitchVelocityCents(e[PitchVelSens], vel)
                      + s.detuneCents + laws::fineKeyFollowCents(e[Fine], e[FineKeyFollow], key)
                      + (s.kit || !s.tuningScale ? 0.0f : laws::microTuningCents(s.tuningScale, s.tuningRoot, key))
                      + (e[PitchRandom] ? laws::randomPitchCents(e[PitchRandom], (rand_ = rand_ * 1664525u + 1013904223u) >> 8) : 0.0f);
    const float ratio = std::pow(2.0f, cents / 1200.0f) * float(double(sv.rate) / sr_);
    v.baseStep = std::min<double>(ratio, kMaxStep);
    p.pos[i] = 0;
    p.step[i] = int64_t(std::llround(v.baseStep * 4294967296.0));
    p.dstep[i] = 0;
    // portamento: the note's glide (shortcut: a layer held back by a key-on delay starts it whole, from where the note began)
    p.f[GLO][i] = sl.glideStep > 0 ? sl.glide : 0.0f;
    p.f[GLS][i] = sl.glideStep;
    // level: velocity, level scaling, element level, the region's level, staging
    laws::Velocity vl{e[AmpVelSens], e[AmpVelOffset], e[AmpVelCurve]};
    float level = laws::velocityGain2048(vl, vel2048);
    bool scaling = e[AmpKeyFollow] != 0;
    for (int k = 0; k < 4; ++k) scaling |= e[AmpScalingOffset1 + k] != 0;
    if (scaling) {
        laws::LevelScaling ls;
        for (int k = 0; k < 4; ++k) { ls.keys[k] = e[AmpScalingKey1 + k]; ls.offsets[k] = e[AmpScalingOffset1 + k]; }
        ls.keyFollow = e[AmpKeyFollow]; ls.level = e[AmpLevel];
        level *= laws::levelScalingGain(ls, key);
    }
    level *= std::pow(10.0f, (float(r.level) / 100.0f) * 0.05f);
    level *= float(std::pow(10.0, kStagingDb / 20.0));
    level *= 1.0f / 32768.0f;  // 16-bit sample values to full scale
    // the element's velocity cross fade: a straight line in amplitude across the widened limits (K55)
    level *= velXfadeGain(vel, e[VelLo], e[VelHi], e[VelXfade]);
    // filter type 21: no section, a flat response at a filter's level: the filter gain and the EQ boosts apply, the
    // element's number does not (measured: data/measurements/filter-types-2026-12-05b, docs/acceptance.md (t))
    const ModelConfig& mod = sl.model;
    const bool filtered = s.plan[ri].filter != Filter::Thru || e[FilType] == 21;
    if (!filtered && e[ElementNumber] >= 2) level *= float(std::pow(10.0, double(mod.thruElementDb) / 20.0));
    if (mod.outputGainDb != 0.0f) level *= std::pow(10.0f, mod.outputGainDb / 20.0f);
    if (filtered) {
        level *= laws::filterGain(e[FilGain]);
        // element EQ Boost6/12/18: a flat +6.02/+12.04/+18.06 dB; bypassed with the filter Thru (measured)
        if (e[EqType] >= 2 && e[EqType] <= 4) level *= float(1 << (e[EqType] - 1));
    }
    v.levelRest = level;
    v.level = level * laws::levelGain(e[AmpLevel]);
    // pan: the key bank's pan (the region's, -100..100 as raw 1..127) and the element's added in raw
    // steps, then the element's balance law, mono and stereo alike (measured: docs/acceptance.md (c));
    // random pan depth (D27, the reference's law, docs/acceptance.md (u)): whole raw steps from the depth's distribution,
    // the draw the reference's 8-bit generator, stepped twice for every element voice (its depth 0 or not), the first
    // step the draw; the generator's few states are why the reference leans left at high depths
    const int bankPan = int(std::lround(float(r.pan) / 10000.0f * 63.0f));
    const uint8_t panByte = panRand_ = laws::panDrawStep(panRand_);
    panRand_ = laws::panDrawStep(panRand_);
    const int panDraw = e[PanRandom] ? laws::randomPanSteps(e[PanRandom], panByte) : 0;
    // alternate pan depth (measured, docs/acceptance.md (v)): the note's side, in raw steps in the same sum, one clamp
    const int alt = e[PanAlternate] ? laws::alternatePanSteps(e[PanAlternate], altSide) : 0;
    const int pscale = e[PanScaling] ? laws::scalingPanSteps(e[PanScaling], key) : 0;
    const int elPan = s.elementPanSw ? (e[AmpPan] + panDraw + alt + pscale) : 64;
    v.panRaw = int16_t(std::max(1, std::min(127, elPan + bankPan)));
    laws::balanceGains(v.panRaw, v.panL, v.panR);
    // the part LFO's slots here: the element's switch and depth ratio for each (the ratio measured to act on the cutoff only)
    for (int j = 0; j < s.lfo.slots; ++j) {
        if (e[PlfoBoxSw1 + s.lfo.slot[j]]) { v.lfoSlots = uint8_t(v.lfoSlots | 1 << j); v.plfo = uint8_t(v.plfo | 1 << s.lfo.dest[j]); }
        v.lfoRatio[j] = uint8_t(e[PlfoRatio1 + s.lfo.slot[j]]);
    }
    v.soundGain = gain_[sl.sound]; v.soundPanL = panL_[sl.sound]; v.soundPanR = panR_[sl.sound];
    // the amplitude envelope with its time shifts
    AmpEnv& a = v.amp;
    laws::TimeScaling ts{e[AmpEgVelTimeSegments], e[AmpEgVelTime], e[AmpEgKeyTime], e[AmpEgKeyTimeCenter], e[AmpEgKeyTimeRelease]};
    const laws::TimeShifts sh = laws::timeShifts(ts, key, vel);
    auto clampIndex = [](int x) { return std::max(0, std::min(127, x)); };
    const int16_t* po = partOffset_[sl.sound];
    a.attackTime = clampIndex(clampIndex(e[AmpEgAttack] + 2 * po[PartOffAegAttack]) + noteOnSteps(s, e, sl.sound, channel, laws::BoxAegAttack) - sh.attack);
    // the amplitude envelope's decay 1 and decay 2 times (destinations 76 and 77): the box set's slots
    // sum and clamp to -128..127, are added to the element's time bytes, and the sum clamps to 0..127 before the time
    // scaling
    a.decay1Time = clampIndex(clampIndex(clampIndex(e[AmpEgDecay1] + 2 * po[PartOffAegDecay]) + noteOnSteps(s, e, sl.sound, channel, laws::BoxAegDecay1)) - sh.decay);
    a.decay2Time = clampIndex(clampIndex(clampIndex(e[AmpEgDecay2] + 2 * po[PartOffAegDecay]) + noteOnSteps(s, e, sl.sound, channel, laws::BoxAegDecay2)) - sh.decay);
    a.releaseTime = clampIndex(e[AmpEgRelease] - sh.release);
    v.releaseBase = a.releaseTime;
    v.halfDamper = e[HalfDamper] != 0; v.halfDamperTime = e[HalfDamperTime];
    a.initialLevel = e[AmpEgInitialLevel]; a.attackLevel = e[AmpEgAttackLevel];
    a.decay1Level = e[AmpEgDecay1Level]; a.decay2Level = clampIndex(e[AmpEgDecay2Level] + 2 * po[PartOffAegSustain]);
    a.gain = laws::levelGain(a.initialLevel);
    a.db = toDb(a.gain, double(mod.ampFloorDb));
    a.last = clock_ - 1;
    ampEnter(a, AmpEnv::Attack, sr_, mod);
    // the pitch envelope (37.5 cents a step) and the filter envelope (75)
    // base: the element's hold time; holdBox/atkBox/dcyBox/dcy2Box: the note-on steps of the boxes on the envelope's
    // hold, attack, decay 1 and decay 2 times (FEG: 80-83; PEG: 70-73)
    auto cenv = [&](CentsEnv& c, int base, int depthValue, int velDepth, int curve, int segs, int vt, int kt, int ktc, float perStep, float& scale, int holdBox, int atkBox, int dcyBox, int dcy2Box) {
        scale = laws::filterDepthVelocityFactor(e[velDepth], e[curve], vel);
        int32_t t[5] = {e[base], e[base + 1], e[base + 2], e[base + 3], e[base + 4]};
        // the boxes' steps, each toward zero and the sum within +-span (noteOnSteps), added to the element's time and
        // clamped before the time scaling, as the reference clamps the element byte plus its box sum
        t[0] = clampIndex(t[0] + holdBox); t[1] = clampIndex(t[1] + atkBox); t[2] = clampIndex(t[2] + dcyBox); t[3] = clampIndex(t[3] + dcy2Box);
        if (e[vt] != 0 || e[kt] != 0) {
            laws::TimeScaling s2{e[segs], e[vt], e[kt], e[ktc], 127};  // shortcut (the fork's): the release gets the whole key shift
            const laws::TimeShifts h = laws::timeShifts(s2, key, vel);
            t[1] = clampIndex(t[1] - h.attack); t[2] = clampIndex(t[2] - h.decay); t[3] = clampIndex(t[3] - h.decay); t[4] = clampIndex(t[4] - h.release);
        }
        for (int k = 0; k < 5; ++k) {
            c.time[k] = t[k];
            c.level[k] = float(double(laws::pitchLevelCents(e[base + 5 + k], depthValue)) * (perStep / 37.5f) * scale);
        }
        c.last = clock_ - 1;
        centsStart(c, sr_);
    };
    float fs = 1, ps = 1;
    v.feg.filter = true;
    const int fegDepth = std::max(-64, std::min(63, e[FilEgDepth] + noteOnSteps(s, e, sl.sound, channel, laws::BoxFegDepth)));
    cenv(v.feg, FilEgHold, fegDepth, FilEgVelDepth, FilEgVelDepthCurve, FilEgVelTimeSegments, FilEgVelTime, FilEgKeyTime, FilEgKeyTimeCenter, 75.0f, fs,
         noteOnSteps(s, e, sl.sound, channel, laws::BoxFegHold),
         noteOnSteps(s, e, sl.sound, channel, laws::BoxFegAttack), noteOnSteps(s, e, sl.sound, channel, laws::BoxFegDecay1),
         noteOnSteps(s, e, sl.sound, channel, laws::BoxFegDecay2));  // filter envelope hold/attack/decay 1/decay 2 (80-83)
    const int pegDepth = std::max(-64, std::min(63, e[PitchEgDepth] + noteOnSteps(s, e, sl.sound, channel, laws::BoxPegDepth)));
    cenv(v.peg, PitchEgHold, pegDepth, PitchEgVelDepth, PitchEgVelDepthCurve, PitchEgVelTimeSegments, PitchEgVelTime, PitchEgKeyTime, PitchEgKeyTimeCenter, 37.5f, ps,
         noteOnSteps(s, e, sl.sound, channel, laws::BoxPegHold),
         noteOnSteps(s, e, sl.sound, channel, laws::BoxPegAttack), noteOnSteps(s, e, sl.sound, channel, laws::BoxPegDecay1),
         noteOnSteps(s, e, sl.sound, channel, laws::BoxPegDecay2));  // pitch envelope hold/attack/decay 1/decay 2 (70-73)
    v.pegScale = ps;
    // the filter: cutoff with key follow and velocity
    const float keyCents = float(e[FilKeyFollow] - 64) * 3.125f * float(key - 60) + laws::cutoffVelocityCents(e[FilCutoff], e[FilVelSens], vel);
    const int32_t cutBase = std::max(0, std::min(1023, int(e[FilCutoff]) + 8 * po[PartOffCutoff]));
    const float scaled = std::max(0.0f, std::min(1023.0f, float(cutBase) + laws::cutoffScalingSteps(e + FilScalingKey1, e + FilScalingOffset1, key)));
    p.f[C0][i] = laws::cutoffCents(scaled) + keyCents + mod.cutoffOffsetCents;
    v.keyCents = keyCents + laws::cutoffCents(scaled) - laws::cutoffCents(float(cutBase)) + mod.cutoffOffsetCents;  // the boxes move the base index
    v.element = e;
    const int16_t resonance = int16_t(laws::resonanceAtVelocity(e[FilResonance], e[FilResVelSens], vel));
    const int16_t bases[6] = {e[FilCutoff], resonance, e[AmpLevel], 0, 0, e[FilHpfCutoff]};
    for (int k = 0; k < 6; ++k) { v.base[k] = bases[k]; v.moved[k] = 0; }
    p.f[DAMP][i] = laws::filterDamping(resonance) * mod.resonanceScale;
    p.f[OFS][i] = isDualFilter(s.plan[ri].filter)
        ? 75.0f * float(e[FilDistance] >= 127 ? 128 : e[FilDistance])
        : laws::filterOffsetCents(e[FilType], scaled, resonance);
    const float topCents = float(1200.0 * std::log2(double(mod.filterTopHz) / 440.0));
    p.f[TOPC][i] = (e[FilType] == 3 && mod.filterTopHz == float(laws::kTopHz)) ? laws::sectionTopCents(e[FilType], resonance) : topCents;
    for (int k = ST0; k < ST0 + 16; ++k) p.f[k][i] = 0;
    v.hpfCents = laws::hpfKeyCents(e[FilHpfKeyFollow], key);
    if (s.plan[ri].filter == Filter::LowHigh || s.plan[ri].filter == Filter::PoleHigh)
        designHigh(p, i, laws::filterCutoffHz(e[FilHpfCutoff], v.hpfCents), rate_, double(mod.filterTopHz));
    // the element EQ (with a filter or filter type 21; type 18 thru bypasses it, measured)
    laws::Biquad bq;
    v.eq = filtered && laws::elementEq(e[EqType], e[EqQ], e[EqFreq1], e[EqGain1], e[EqFreq2], e[EqGain2], sr_, bq);
    p.f[EB0][i] = float(bq.b0); p.f[EB1][i] = float(bq.b1); p.f[EB2][i] = float(bq.b2); p.f[EA1][i] = float(bq.a1); p.f[EA2][i] = float(bq.a2);
    for (int k = ES0; k < ES0 + 4; ++k) p.f[k][i] = 0;
    // the element LFO in reference mode, through the mod wheel's controller sets
    if (e[ElfoMode] == 0) { v.lfoPitchRatio = e[ElfoPitchRatio]; v.lfoAmpRatio = e[ElfoAmpRatio]; }
    v.mods = s.boxes || s.keyBoxes || v.lfoPitchRatio != 0 || v.lfoAmpRatio != 0 || offsetOn_[sl.sound];
    v.fresh = true;
    v.curCents = 1e30f; v.curPitch = 0;
    float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
    ampFields(a, f, int(i));
    p.f[GL][i] = p.f[GR][i] = 0; p.f[DGL][i] = p.f[DGR][i] = 0;
    p.f[ELFO_PH][i] = 0;
}

// One element voice into its release at a release index (from where its envelope stands); the cents
// envelopes enter theirs the first time.
// A destination read when the note starts: its boxes (the element's switch for each) and the sound's offset, each
// toward zero, the sum within +-span.
int32_t Core::noteOnSteps(const Compiled& s, const int16_t* e, uint32_t sound, int ch, int dest, float keyPressure) const {
    int32_t step = offset_[sound][dest];
    for (uint32_t b = 0; b < s.boxes; ++b) {
        const Compiled::Box& x = s.box[b];
        if (x.dest != dest || (e && !e[boxSwParam(x.number)])) continue;
        const float o = std::max(-8192.0f, std::min(8192.0f, (laws::boxCurveAt(x.curve, boxSourceOf(sound, ch, x.src)) + x.off - 1024.0f) * x.ratio * 0.125f));
        step += int32_t(o * float(laws::kBoxSpan[dest]) / 8192.0f);
    }
    if (keyPressure >= 0.0f && s.keyBoxes) {
        const float kp = laws::boxSource(int(std::lround(keyPressure * 127.0f)));
        for (uint32_t b = 0; b < s.keyBoxes; ++b) {
            const Compiled::KeyBox& x = s.keyBox[b];
            if (x.dest != dest || (e && !e[KeyBoxSw1 + x.number])) continue;
            const float o = std::max(-8192.0f, std::min(8192.0f, (laws::boxCurveAt(x.curve, kp) + x.off - 1024.0f) * x.ratio * 0.125f));
            step += int32_t(o * float(laws::kBoxSpan[dest]) / 8192.0f);
        }
    }
    return std::max<int32_t>(-laws::kBoxSpan[dest], std::min<int32_t>(laws::kBoxSpan[dest], step));
}

bool Core::isMono_(const Compiled& s, uint32_t sound, int ch) const {
    if (!s.monoBox && !offsetOn_[sound]) return s.mono;
    // Reference encodes 0 = Mono, 1 = Poly; box 53 adds raw steps to that mode (measured: negative -> mono, positive -> poly).
    const int32_t mode = (s.mono ? 0 : 1) + noteOnSteps(s, nullptr, sound, ch, laws::BoxMonoPoly);
    return mode <= 0;
}

// Which elements a note starts (bit e: element e), by each element's trigger mode and group (the fork's law, measured
// there: K51, xa1): normal elements always, and switch elements by the part's switches 1 and 2 at the note (on from half
// way); cycle, per group the next element in order that covers the note, from where the group left off (a note no cycle
// element of the group covers starts it over); random, per group one 8-bit draw r taking the (r n / 255)th of the n
// covering elements (the draw of 255 takes the part's first element if it is one of them, else none). Legato elements
// play only in a mono part, on a note while another key is held (a held key started again counts itself), in a group with
// a plain element (normal, cycle, random or an A.SW element whose switch is on, whatever its limits); the group's plain
// elements give way to them, cycle and random play on. `otherNotesHeld` is the sound's held keys besides this note.
uint32_t Core::selectElements(const Compiled& s, uint32_t sound, int key, int vel, int otherNotesHeld) {
    uint32_t covering = 0, cycle[8] = {}, random[8] = {}, plays = 0;
    bool plain[8] = {}, legato[8] = {};
    for (uint32_t i = 0; i < s.regions; ++i) {
        const Region& r = s.region[i];
        if (key >= r.loKey && key <= r.hiKey && vel >= r.loVel && vel <= r.hiVel) covering |= 1u << r.element;
    }
    const bool sw1 = control_[sound][16] >= 0.5f, sw2 = control_[sound][17] >= 0.5f;
    auto switchedOn = [&](int mode) {  // the A.SW modes by the switches; the others always
        return mode == 5 ? (!sw1 && !sw2) : mode == 6 ? sw1 : mode == 7 ? sw2 : true;
    };
    uint32_t present = 0;  // the part's elements (the unused element slots are none)
    for (uint32_t i = 0; i < s.regions; ++i) present |= 1u << s.region[i].element;
    for (uint32_t e = 0; e < kMaxElements; ++e) {  // a group's plain element, whatever its limits (key-off ones are not)
        const int16_t* v = s.element[e].v;
        if ((present >> e & 1) && v[TriggerMode] != 1 && v[TriggerMode] != 2 && switchedOn(v[TriggerMode])) plain[v[ElementGroup] - 1] = true;
    }
    for (uint32_t e = 0; e < kMaxElements; ++e) {
        if (!(covering >> e & 1)) continue;
        const int16_t* v = s.element[e].v;
        const int g = v[ElementGroup] - 1;
        switch (v[TriggerMode]) {
        case 1: legato[g] = true; break;
        case 3: cycle[g] |= 1u << e; break;
        case 4: random[g] |= 1u << e; break;
        default: break;
        }
    }
    for (int g = 0; g < 8; ++g) {
        if (!cycle[g]) cycle_[sound][g] = 0;
        else {
            uint32_t e = cycle_[sound][g];
            while (e < kMaxElements && !(cycle[g] >> e & 1)) ++e;
            if (e == kMaxElements) for (e = 0; !(cycle[g] >> e & 1); ++e) {}
            plays |= 1u << e;
            cycle_[sound][g] = uint8_t((e + 1) % kMaxElements);
        }
        if (random[g]) {
            draw_[sound] = draw_[sound] * 1664525u + 1013904223u;
            uint32_t n = 0;
            for (uint32_t m = random[g]; m; m &= m - 1) ++n;
            const uint32_t k = (draw_[sound] >> 24) * n / 255;
            for (uint32_t e = 0, seen = 0; e < kMaxElements; ++e)
                if ((random[g] >> e & 1) && seen++ == k) plays |= 1u << e;
            if (k == n && (random[g] & 1) && s.element[0].v[ElementNumber] == 1) plays |= 1u;
        }
    }
    const bool mono = s.mono && otherNotesHeld > 0;
    for (uint32_t e = 0; e < kMaxElements; ++e) {
        if (!(covering >> e & 1)) continue;
        const int16_t* v = s.element[e].v;
        const int g = v[ElementGroup] - 1;
        const int mode = v[TriggerMode];
        const bool on = mode == 1 ? (mono && plain[g])
                        : mode == 2 ? true  // key-off elements start at the note's end (startKeyOff), legato or not
                        : mode == 3 || mode == 4 ? (plays >> e & 1)
                        : switchedOn(mode) && !(mono && legato[g]);
        if (on) plays |= 1u << e;
    }
    return plays;
}

void Core::releaseLayer(Pool& p, uint32_t i, int32_t index) {
    VoiceScalar& v = p.v[i];
    const ModelConfig& mod = slot_[v.slot].model;
    ampAdvance(v.amp, clock_ - 1, sr_, mod);
    // the release's boxes, read now (measured: the wheel's value at the note-off counts)
    if (const Compiled* s = sound_[v.sound])
        if (s->boxes || offsetOn_[v.sound]) index = std::max(0, std::min(127, index + noteOnSteps(*s, v.element, v.sound, v.channel, laws::BoxAegRelease)));
    if (v.amp.stage != AmpEnv::Done && v.amp.stage != AmpEnv::Fade) {
        v.amp.again = v.amp.stage == AmpEnv::Release;
        v.amp.releaseTime = index;
        ampEnter(v.amp, AmpEnv::Release, sr_, mod);
    }
    float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
    ampFields(v.amp, f, int(i));
    if (!v.releasing) {
        // the filter and pitch envelopes' release times (destinations 84 and 74), read at the key-off as the
        // amplitude envelope's release is: the box set's slots sum, are added to the element's byte and clamp to 0..127
        if (const Compiled* s = sound_[v.sound])
            if (s->boxes || offsetOn_[v.sound]) {
                v.feg.time[4] = std::max(0, std::min(127, v.feg.time[4] + noteOnSteps(*s, v.element, v.sound, v.channel, laws::BoxFegRelease)));
                v.peg.time[4] = std::max(0, std::min(127, v.peg.time[4] + noteOnSteps(*s, v.element, v.sound, v.channel, laws::BoxPegRelease)));
            }
        for (CentsEnv* c : {&v.feg, &v.peg}) {
            centsAdvance(*c, clock_ - 1, sr_);
            if (c->stage != CentsEnv::Release && c->stage != CentsEnv::Done) centsEnter(*c, CentsEnv::Release, sr_);
        }
    }
    v.releasing = true;
    v.steady = false;
    v.quiet = quietLevel(p, i);
}

// The quiet end of a release: a released voice ends once its output gain is below -96 dBFS (a departure from the
// envelope's full span, docs/design.md). The bound on its output with its source at full scale, over the envelope:
// the element's constant gain (velocity, key scaling, region level, staging, filter gain and EQ boost), its element
// level (at the top when a box or the part LFO moves it), the note's volume, the sound's level and the louder side of
// the pans (the top when the part LFO pans), the filter's resonant peak (each section at its damping, the resonance
// at the top when a box or the part LFO moves it) and the element EQ's two bands' boosts. Returns the envelope level
// at which that product is -96 dBFS.
float Core::quietLevel(const Pool& p, uint32_t i) const {
    const VoiceScalar& v = p.v[i];
    const Compiled* s = sound_[v.sound];
    auto reach = [&](int dest, int lfo, int hi) {
        bool moves = v.plfo >> lfo & 1;
        for (uint32_t b = 0; s && v.element && b < s->boxes; ++b) moves |= s->box[b].dest == dest && v.element[boxSwParam(s->box[b].number)];
        return moves ? hi : std::max(0, std::min(hi, v.base[dest] + v.moved[dest]));
    };
    double g = double(v.levelRest) * 32768.0 * laws::levelGain(reach(laws::BoxLevel, laws::LfoLevel, 127)) * v.volume * v.soundGain;
    const bool panMoves = (v.plfo >> laws::LfoPan & 1) || (s && s->panBox);
    g *= panMoves ? 1.0 : std::max(v.panL * v.soundPanL, v.panR * v.soundPanR);
    if (p.plan.filter != Filter::Thru) {
        const double peak = std::max(1.0, 1.0 / laws::filterDamping(reach(laws::BoxResonance, laws::LfoResonance, 127)));
        g *= peak * peak;
        if (isDualFilter(p.plan.filter)) g *= 2.0;
    }
    if (v.eq && v.element) g *= std::pow(10.0, (std::max(0, v.element[EqGain1] - 64) + std::max(0, v.element[EqGain2] - 64)) * 0.375 / 20.0);
    return g > 0 ? float(std::pow(10.0, -96.0 / 20.0) / g) : 1e30f;
}

// A half damper element's release under the pedal: its release index moves from its own (pedal up)
// to the half damper time (pedal down), in proportion to the pedal (measured: docs/acceptance.md (g))
static int32_t pedalIndex(const VoiceScalar& v, float pedal) {
    return int32_t(std::lround(v.releaseBase + (v.halfDamperTime - v.releaseBase) * pedal / 127.0f));
}

// Key-off elements: the note's regions in element trigger mode "key off" start when the note ends (the
// key's release, or the sustain pedal's when it holds the note: measured, docs/acceptance.md (g)), at
// the note's key and velocity, and release 2.0 s after they start (the fork's K42, measured there).
void Core::startKeyOff(uint32_t voice) {
    Slot& sl = slot_[voice];
    if (!sl.keyOff) return;
    sl.keyOff = false;
    sl.glideStep = 0;  // a key-off element sounds at the note's own pitch (shortcut: not measured with portamento)
    const Compiled* s = sound_[sl.sound];
    if (!s) return;
    // alternate pan depth (measured, docs/acceptance.md (v)): the key-off elements take the sound's own key-off side,
    // the parameter's sign the first time, flipped at each note's key-off start (not the note's own side)
    const int altSide = altOffSide_[sl.sound];
    altOffSide_[sl.sound] ^= 1u;
    for (uint32_t ri = 0; ri < s->regions && sl.layers < kMaxLayers; ++ri) {
        const Region& r = s->region[ri];
        if (sl.key < r.loKey || sl.key > r.hiKey || sl.vel < r.loVel || sl.vel > r.hiVel || s->element[r.element].v[TriggerMode] != 2) continue;
        const uint8_t before = sl.layers;
        startLayer(voice, *s, ri, sl.key, sl.vel, sl.vel2048, sl.channel, altSide);
        if (sl.layers > before) {
            Pool& p = pool_[sl.pool[sl.layers - 1]];
            p.v[p.n - 1].releaseAt = clock_ + std::llround(2.0 * sr_);
        }
    }
}

// A note's held-back layers no longer start (the note ended before its key-on delay); the slot ends if nothing sounds.
void Core::dropPending(Slot& sl) {
    if (!sl.pending) return;
    sl.pending = 0;
    --pendingSlots_;
    if (!sl.layers && !sl.keyOff && !sl.monoHeld) sl.on = false;
}

// Mono mode: the newest held key of the sound starts again (the fork's hdNoteOff, measured there: xa1), as a
// legato note (a held key started again counts itself). The ended note is not a candidate.
void Core::restartMono_(uint32_t sound, uint32_t ended) {
    uint32_t best = kMaxVoices;
    uint64_t newest = 0;
    for (uint32_t k = 0; k < kMaxVoices; ++k) {
        const Slot& o = slot_[k];
        if (k == ended || !o.on || o.keyUp || o.sound != sound || !o.monoHeld) continue;
        if (best == kMaxVoices || o.serial > newest) { best = k; newest = o.serial; }
    }
    if (best == kMaxVoices) return;
    monoNote_[sound] = uint8_t(best + 1);
    noteOn_(best, sound, slot_[best].channel, slot_[best].key, slot_[best].vel, slot_[best].vel2048, true);
}

int64_t Core::startPending_() {
    int64_t next = INT64_MAX;
    for (uint32_t v = 0; v < kMaxVoices; ++v) {
        Slot& sl = slot_[v];
        if (!sl.pending) continue;
        const Compiled* s = sound_[sl.sound];
        for (int k = 0; k < sl.pending;) {
            if (sl.pendAt[k] > clock_) { next = std::min(next, sl.pendAt[k]); ++k; continue; }
            if (s) startLayer(v, *s, sl.pendRegion[k], sl.key, sl.vel, sl.vel2048, sl.channel, sl.altSide);
            --sl.pending; sl.pendRegion[k] = sl.pendRegion[sl.pending]; sl.pendAt[k] = sl.pendAt[sl.pending];
        }
        if (!sl.pending) { --pendingSlots_; if (!sl.layers && !sl.keyOff && !sl.monoHeld) sl.on = false; }
    }
    return next;
}

void Core::keyUp(uint32_t voice) {
    if (voice >= kMaxVoices || !slot_[voice].on || slot_[voice].keyUp) return;
    Slot& sl = slot_[voice];
    sl.keyUp = true;
    const uint8_t layers = sl.layers;
    for (int k = 0; k < layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) {
            VoiceScalar& v = p.v[i];
            if (v.id != sl.id[k] || !v.halfDamper || v.releasing) continue;
            v.pedalRelease = true;
            // the envelope's decays go on under the pedal; the half damper's release starts at the
            // sustain (measured: a piano, in its decay, plays on as held; a sustaining sine releases)
            ampAdvance(v.amp, clock_ - 1, sr_, sl.model);
            if (v.amp.stage == AmpEnv::Sustain) releaseLayer(p, i, pedalIndex(v, pedal_[sl.channel]));
        }
    }
    // a mono part's held key whose voice was cut: nothing is left to hold
    sl.monoHeld = false;
    if (!sl.layers && !sl.pending) sl.on = false;
}

void Core::noteOff(uint32_t voice) {
    if (voice >= kMaxVoices || !slot_[voice].on) return;
    Slot& sl = slot_[voice];
    const uint8_t layers = sl.layers;
    const uint8_t sound = sl.sound;
    if (sound_[sound] && sound_[sound]->kit) {
        // drum keys ignore note-off unless receive_note_off is on; when on, they fade on the measured
        // 25 ms/60 dB line (chokeRelease)
        if (sl.rcvNoteOff && !sl.choked) {
            sl.choked = true;
            chokeRelease(voice);
        }
        sl.keyUp = true;
        if (!sl.layers && !sl.pending) sl.on = false;
        return;
    }
    startKeyOff(voice);  // key-off elements sound when the note ends, under the pedal at its release (measured)
    sl.keyUp = true;
    dropPending(sl);
    for (int k = 0; k < layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) {
            VoiceScalar& v = p.v[i];
            if (v.id != sl.id[k] || v.releaseAt) continue;
            if (v.releasing && !v.pedalRelease) continue;
            v.pedalRelease = false;
            releaseLayer(p, i, std::max(0, std::min(127, int(v.releaseBase) + 2 * partOffset_[v.sound][PartOffAegRelease])));  // everything up to the frame before this one; the release starts here
        }
    }
    sl.monoHeld = false;
    if (!sl.layers && !sl.pending) sl.on = false;  // a held key whose voice was cut: the note ends here
    // mono mode: the newest held key starts again when the sounding note ends (the fork's hdNoteOff)
    if (sound_[sound] && isMono_(*sound_[sound], sound, sl.channel) && monoNote_[sound] == voice + 1) {
        monoNote_[sound] = 0;
        restartMono_(sound, voice);
    }
}

void Core::setSustain(int ch, float x) {
    if (ch < 0 || ch >= 16) return;
    pedal_[ch] = 127.0f * std::max(0.0f, std::min(1.0f, x));
    for (auto& p : pool_)
        for (uint32_t i = 0; i < p.n; ++i)
            // a half damper element in its release follows the pedal, also when the pedal comes down only after
            // the key went up (measured: docs/acceptance.md (g))
            if (p.v[i].channel == ch && p.v[i].halfDamper && p.v[i].releasing && p.v[i].amp.stage == AmpEnv::Release)
                releaseLayer(p, i, pedalIndex(p.v[i], pedal_[ch]));
}

void Core::choke(uint32_t voice, uint32_t frames) {
    if (voice >= kMaxVoices || !slot_[voice].on) return;
    Slot& sl = slot_[voice];
    dropPending(sl);
    for (int k = 0; k < sl.layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) {
            VoiceScalar& v = p.v[i];
            if (v.id != sl.id[k]) continue;
            ampAdvance(v.amp, clock_ - 1, sr_, sl.model);
            if (v.amp.stage == AmpEnv::Done) continue;
            v.releasing = true;
            v.steady = false;
            v.amp.stage = AmpEnv::Fade; v.amp.ramp = true; v.amp.target = 0; v.cut = true;
            v.amp.step = -v.amp.gain / double(std::max<uint32_t>(1, frames));
            if (v.amp.step == 0) v.amp.step = -1e-12;
            float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
            ampFields(v.amp, f, int(i));
            p.f[LO][i] = 0;
        }
    }
}

// A key assign Single re-struck key (the shell's call): the earlier note falls on a straight line in dB at
// laws::kSingleRetriggerSecondsPer60dB from the level it stands at (the release segment entered again keeps the
// rate from where it stands), whatever the element's release time, and the slot is free at the release's end.
// Returns the frames the fade takes, for the shell's choke countdown.
uint32_t Core::chokeRelease(uint32_t voice) {
    if (voice >= kMaxVoices || !slot_[voice].on) return 0;
    Slot& sl = slot_[voice];
    dropPending(sl);
    uint32_t frames = 0;
    for (int k = 0; k < sl.layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) {
            VoiceScalar& v = p.v[i];
            if (v.id != sl.id[k]) continue;
            ampAdvance(v.amp, clock_ - 1, sr_, sl.model);
            if (v.amp.stage == AmpEnv::Done || v.amp.stage == AmpEnv::Fade) continue;
            v.amp.again = true;
            v.amp.releaseOverride = double(sl.model.singleRetriggerSecondsPer60dB);
            ampEnter(v.amp, AmpEnv::Release, sr_, sl.model);
            v.releasing = true;
            v.steady = false;
            v.cut = true;
            float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
            ampFields(v.amp, f, int(i));
            v.quiet = quietLevel(p, i);  // the release's end: the envelope level its output is -96 dBFS at
            const double endDb = v.quiet > 0.0 ? 20.0 * std::log10(double(v.quiet)) : double(sl.model.ampFloorDb);
            frames = std::max(frames, uint32_t(std::max(0.0, (v.amp.db - endDb) * double(sl.model.singleRetriggerSecondsPer60dB) / 60.0 * sr_) + 1.0));
        }
    }
    return frames;
}

void Core::free_(Pool& p, uint32_t i) {
    dropStream(scratch_, p.v[i]);
    const uint32_t last = --p.n;
    --live_;
    if (!last) activePools_ &= ~(uint64_t(1) << (&p - pool_));
    if (i != last) {
        for (int k = 0; k < NFIELDS; ++k) p.f[k][i] = p.f[k][last];
        p.pos[i] = p.pos[last]; p.step[i] = p.step[last]; p.dstep[i] = p.dstep[last]; p.kernel[i] = p.kernel[last];
        p.v[i] = p.v[last];
    }
    // the vacated slot renders silence through finite coefficients
    for (int k = ST0; k < ST0 + 16; ++k) p.f[k][last] = 0;
    p.f[G][last] = p.f[GL][last] = p.f[GR][last] = p.f[DGL][last] = p.f[DGR][last] = 0;
    p.f[C0][last] = p.f[CENTS][last] = 0; p.f[DAMP][last] = 2;
    p.f[EB0][last] = 1; for (int k = EB1; k < NFIELDS; ++k) p.f[k][last] = 0;  // the EQ: identity, silent states
}

void Core::kill(uint32_t voice) {
    if (voice >= kMaxVoices) return;
    Slot& sl = slot_[voice];
    if (sl.pending) --pendingSlots_;
    if (!sl.on) { sl = Slot{}; return; }
    for (int k = 0; k < sl.layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].id == sl.id[k]) { free_(p, i); break; }
    }
    sl = Slot{};
}

void Core::setVolume(uint32_t voice, float g) {
    if (voice >= kMaxVoices || !slot_[voice].on) return;
    Slot& sl = slot_[voice];
    sl.volume = g;
    for (int k = 0; k < sl.layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].id == sl.id[k]) { p.v[i].volume = g; p.v[i].dirty = true; if (p.v[i].releasing) p.v[i].quiet = quietLevel(p, i); }
    }
}

void Core::setPitchBend(int ch, float x) {
    if (ch < 0 || ch >= 16) return;
    bend_[ch] = std::max(-1.0f, std::min(1.0f, x));
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].channel == ch) p.v[i].dirty = true;
}
void Core::setSource(int ch, int src, float x) {
    if (ch < 0 || ch >= 16) return;
    x = std::max(0.0f, std::min(1.0f, x));
    if (src == 2) pressure_[ch] = x; else if (src == 3) foot_[ch] = x; else if (src == 7) breath_[ch] = x; else return;
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].channel == ch) p.v[i].dirty = true;
}
void Core::setVoicePressure(uint32_t voice, float x) {
    if (voice >= kMaxVoices || !slot_[voice].on || !std::isfinite(x)) return;
    Slot& sl = slot_[voice];
    sl.keyPressure = std::max(0.0f, std::min(1.0f, x));
    for (int k = 0; k < sl.layers; ++k) {
        Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].id == sl.id[k]) { p.v[i].dirty = true; break; }
    }
}
void Core::setKeyPressure(int ch, int key, float x) {
    if (ch < 0 || ch >= 16 || key < 0 || key > 127 || !std::isfinite(x)) return;
    for (uint32_t s = 0; s < kMaxVoices; ++s)
        if (slot_[s].on && slot_[s].channel == ch && slot_[s].key == key) setVoicePressure(s, x);
}
void Core::setControl(uint32_t s, int src, float x) {
    if (s >= kMaxSounds || src < 0 || src >= kControls || !(x == x)) return;
    control_[s][src] = std::max(0.0f, std::min(1.0f, x));
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].sound == s) p.v[i].dirty = true;
}
void Core::setOffset(uint32_t s, int dest, float steps) {
    static_assert(kOffsets == laws::kBoxDests, "one offset a box destination");
    if (s >= kMaxSounds || dest < 0 || dest >= kOffsets || !(steps == steps)) return;
    const float span = float(laws::kBoxSpan[dest]);
    offset_[s][dest] = int32_t(std::max(-span, std::min(span, steps)));  // toward zero, as a box's steps
    offsetsMoved(s);
}
void Core::setElementOffset(uint32_t s, uint32_t element, float steps) {
    if (s >= kMaxSounds || element >= kMaxElements || !(steps == steps)) return;
    const float span = float(laws::kBoxSpan[laws::BoxLevel]);
    elementOffset_[s][element] = int16_t(std::max(-span, std::min(span, steps)));
    offsetsMoved(s);
}
void Core::setPartOffset(uint32_t s, int which, int32_t value) {
    if (s >= kMaxSounds || which < 0 || which >= kPartOffsets) return;
    const int16_t v16 = int16_t(std::max(-64, std::min(63, int(value))));
    if (partOffset_[s][which] == v16) return;
    partOffset_[s][which] = v16;
    if (which == PartOffCutoff) {
        for (auto& p : pool_) {
            if (p.plan.filter == Filter::Thru) continue;
            for (uint32_t i = 0; i < p.n; ++i) {
                VoiceScalar& v = p.v[i];
                if (v.sound != s) continue;
                const int32_t cutBase = std::max(0, std::min(1023, int(v.base[laws::BoxCutoff]) + 8 * v16));
                const int32_t cut = std::max(0, std::min(1023, cutBase + v.moved[laws::BoxCutoff]));
                p.f[C0][i] = laws::cutoffCents(float(cut)) + v.keyCents;
                if (p.plan.filter == Filter::LowPole || p.plan.filter == Filter::Band) {
                    const int32_t res = std::max(0, std::min(127, v.base[laws::BoxResonance] + v.moved[laws::BoxResonance]));
                    p.f[OFS][i] = laws::filterOffsetCents(v.element[FilType], float(cut), res);
                }
                v.filterMoves = true; v.dirty = true;
            }
        }
    } else if (which == PartOffAegSustain) {
        for (auto& p : pool_)
            for (uint32_t i = 0; i < p.n; ++i) {
                VoiceScalar& v = p.v[i];
                if (v.sound != s || !v.element) continue;
                v.amp.decay2Level = std::max(0, std::min(127, int(v.element[AmpEgDecay2Level]) + 2 * v16));
                if (v.amp.stage == AmpEnv::Sustain) {
                    const ModelConfig& mod = slot_[v.slot].model;
                    v.amp.gain = laws::levelGain(v.amp.decay2Level);
                    v.amp.db = toDb(v.amp.gain, double(mod.ampFloorDb));
                    v.amp.target = v.amp.gain;
                    float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
                    ampFields(v.amp, f, int(i));
                    v.dirty = true; v.steady = false;
                }
            }
    }
}
void Core::offsetsMoved(uint32_t s) {
    bool on = false;
    for (int k = 0; k < kOffsets; ++k) on |= offset_[s][k] != 0;
    for (uint32_t k = 0; k < kMaxElements; ++k) on |= elementOffset_[s][k] != 0;
    offsetOn_[s] = on;
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].sound == s) { p.v[i].dirty = true; p.v[i].mods = true; }
}
float Core::boxSourceOf(uint32_t s, int ch, int src) const {
    if (src == 6 || (src >= 8 && src < kControls)) return laws::controlSource(src, control_[s][src]);
    switch (src) {
    case 0: return std::min(16383.0f, 8192.0f + bend_[ch] * 8192.0f) / 16.0f;  // the 14-bit bend / 16 (measured)
    case 1: return laws::boxSource(int(std::lround(wheel_[ch] * 127.0f)));
    case 2: return laws::boxSource(int(std::lround(pressure_[ch] * 127.0f)));
    case 3: return laws::boxSource(int(std::lround(foot_[ch] * 127.0f)));
    case 7: return laws::boxSource(int(std::lround(breath_[ch] * 127.0f)));
    default: return 1024.0f;  // foot controller 2 rests at the top (measured: CC 4 does not move it)
    }
}
void Core::setModWheel(int ch, float x) {
    if (ch < 0 || ch >= 16) return;
    wheel_[ch] = std::max(0.0f, std::min(1.0f, x));
    for (auto& p : pool_) for (uint32_t i = 0; i < p.n; ++i) if (p.v[i].channel == ch) p.v[i].dirty = true;
}

void Core::setTempo(double bpm) {
    if (!(bpm > 0.0) || bpm > 1000.0) return;  // the host's tempo; a free-running host gives none (0), keep the last
    tempo_ = bpm;
}

void Core::reset() {
    for (auto& p : pool_) { for (uint32_t i = 0; i < p.n; ++i) dropStream(scratch_, p.v[i]); p.n = 0; }
    live_ = 0;
    activePools_ = 0;
    for (auto& s : slot_) s = Slot{};
    for (auto& m : monoNote_) m = 0;  // no mono part has a sounding note now
    for (auto& g : glideFrom_) g = -1;
    noteSerial_ = 0;
    pendingSlots_ = 0;
    rand_ = 0x9e3779b9u;  // the random pitches start over
    panRand_ = 0;  // and the random pans (the reference's generator starts at 0)
    for (auto& b : bend_) b = 0;
    for (auto& w : wheel_) w = 0;
    for (auto& d : pedal_) d = 0;
    for (int c = 0; c < 16; ++c) { pressure_[c] = 0; foot_[c] = 1; breath_[c] = 1; }  // the reference's rest values (inferred: the analog engine's)
    for (auto& t : lfoStart_) t = -1;  // the part LFOs start with their next note
    for (auto& b : lfoBeat_) b = 0;
    for (uint32_t s = 0; s < kMaxSounds; ++s) { lfoPhase_[s] = 0; lfoClock_[s] = -1; lfoSpeedMul_[s] = 1.0f; lfoRand_[s] = 0x9e3779b9u ^ s; }
    stealLeft_ = 0; std::memset(stealBuf_, 0, sizeof stealBuf_);
    for (uint32_t s = 0; s < kMaxSounds; ++s) { for (auto& g : cycle_[s]) g = 0; draw_[s] = 0x2545f491u; altSide_[s] = altOffSide_[s] = 0; }  // the cycles, draws and alternate pans start over
}

void Core::fadeFast(Pool& p, uint32_t i) {
    VoiceScalar& v = p.v[i];
    ampAdvance(v.amp, clock_ - 1, sr_, slot_[v.slot].model);
    v.releasing = true;
    v.steady = false;
    v.amp.stage = AmpEnv::Fade; v.amp.ramp = true; v.amp.target = 0; v.cut = true;
    v.amp.step = -std::max(v.amp.gain, 1e-9) / kSub;
    float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
    ampFields(v.amp, f, int(i));
    p.f[LO][i] = 0;
}

void Core::shed(uint32_t n) {
    for (uint32_t k = 0; k < n; ++k) {
        Pool* best = nullptr; uint32_t bi = 0; float bg = kBig;
        for (uint64_t m = activePools_; m; m &= m - 1) {
            Pool& p = pool_[ctz64(m)];
            for (uint32_t i = 0; i < p.n; ++i) {
                if (p.v[i].amp.stage == AmpEnv::Fade || p.v[i].amp.stage == AmpEnv::Done) continue;
                const float g = p.f[G][i] * p.v[i].level * p.v[i].volume;
                if (g < bg) { bg = g; best = &p; bi = i; }
            }
        }
        if (!best) return;
        fadeFast(*best, bi);
    }
}

Stream* Core::takeStream() {
    for (uint32_t k = 0; k < kStreams; ++k) {
        Stream& s = streams_[(nextStream_ + k) % kStreams];
        if (s.state.load(std::memory_order_acquire) != Stream::Free) continue;
        nextStream_ = (nextStream_ + k + 1) % kStreams;
        return &s;
    }
    return nullptr;
}

// The part LFO at this control step (a voice it reaches): the sound's oscillator through the element's slots, in raw steps
// added to the moved parameters before their limits (the pan's gains to the voice's); returns the pitch's cents.
PV_NOINLINE float Core::partLfo(Pool& p, uint32_t i, int32_t panMoved, float* plfoCutoffOut, float* elfoSpeedOut) {
    VoiceScalar& v = p.v[i];
    const Compiled& snd = *sound_[v.sound];
    const Compiled::Lfo& lf = snd.lfo;
    const ModelConfig& mod = slot_[v.slot].model;
    const int64_t start = lf.reset == 1 ? v.start : lfoStart_[v.sound];
    const double t = std::max(0.0, double(clock_ - start) / sr_ - double(mod.partLfoLagSeconds));
    const float env = laws::partLfoEnvelope(float(t), lf.delay, lf.fadeIn, lf.hold, lf.fadeOut);
    // the oscillator's phase: the free rate from the start's seconds, or, tempo synced, from the beats since the start
    // (the note's own beat for each-on resets, the sound's for the others), so a tempo change does not jump it
    double phase;
    const bool speedMod = lf.speedBox || offsetOn_[v.sound];
    if (lf.syncRate != 0.0f) {
        phase = double(lf.phase) + (beat_ - (lf.reset == 1 ? slot_[v.slot].startBeat : lfoBeat_[v.sound])) * double(lf.syncRate);
    } else if (lf.randomSpeed > 0 || speedMod) {
        const float baseHz = speedMod
            ? laws::partLfoHz(std::max(0, std::min(63, int(lf.rawSpeed) + noteOnSteps(snd, nullptr, v.sound, v.channel, laws::BoxLfoSpeed))))
            : lf.hz;
        const bool each = lf.reset == 1;
        double& ph = each ? slot_[v.slot].lfoPhase : lfoPhase_[v.sound];
        int64_t& clk = each ? slot_[v.slot].lfoClock : lfoClock_[v.sound];
        float& mul = each ? slot_[v.slot].lfoSpeedMul : lfoSpeedMul_[v.sound];
        uint32_t& rng = each ? slot_[v.slot].lfoRand : lfoRand_[v.sound];
        if (clk < start) { ph = double(lf.phase); clk = clock_; }
        else if (clock_ > clk && t > 0.0 && baseHz > 0.0f) {
            const int64_t prevCyc = int64_t(std::floor(ph));
            ph += double(clock_ - clk) / sr_ * double(baseHz * (lf.randomSpeed > 0 ? mul : 1.0f));
            clk = clock_;
            if (lf.randomSpeed > 0 && int64_t(std::floor(ph)) != prevCyc) mul = laws::partLfoRandomSpeedMul(lf.randomSpeed, rng);
        } else if (clock_ > clk) {
            clk = clock_;
        }
        phase = ph;
    } else {
        phase = double(lf.phase) + t * double(lf.hz);
    }
    if (lf.reset == 0 && v.element && v.element[PlfoPhaseOffset]) {
        static const double kPhaseOffset[6] = {0.0, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75};
        phase += kPhaseOffset[v.element[PlfoPhaseOffset]];
    }
    const float w = env * laws::partLfoWave(lf.wave, phase, lf.step, lf.cycle, lf.slope, uint32_t(start) * 2654435761u + v.sound);
    float x[laws::kLfoDests] = {};
    static const int kDepthBox[3] = {laws::BoxLfoDepth1, laws::BoxLfoDepth2, laws::BoxLfoDepth3};
    for (int j = 0; j < lf.slots; ++j) {
        if (!(v.lfoSlots >> j & 1)) continue;
        float amp = lf.depth[j];
        const uint8_t sl = lf.slot[j];
        if (lf.boxMask >> sl & 1)  // slot k's depth moved by its boxes (destinations 57, 58, 59): raw steps, within 0-127
            amp = laws::partLfoDepth(lf.dest[j], std::max(0, std::min(127, int(lf.rawDepth[sl]) + noteOnSteps(snd, v.element, v.sound, v.channel, kDepthBox[sl]))));
        if (lf.dest[j] == laws::LfoCutoff || lf.dest[j] == laws::LfoLevel || lf.dest[j] == laws::LfoResonance || lf.dest[j] == laws::LfoElfoSpeed)
            amp *= float(v.lfoRatio[j]) / 127.0f;  // element's depth ratio (cutoff, level, resonance measured; pitch/pan unscaled)
        x[lf.dest[j]] += amp * w;
    }
    auto at = [&](int k, float lfo, float hi) {
        const float b = k == laws::BoxCutoff ? float(std::max(0, std::min(1023, int(v.base[k]) + 8 * partOffset_[v.sound][PartOffCutoff]))) : float(v.base[k]);
        return std::max(0.0f, std::min(hi, b + float(v.moved[k]) + lfo));
    };
    if (p.plan.filter != Filter::Thru && (v.plfo & (1 << laws::LfoCutoff | 1 << laws::LfoResonance))) {
        p.f[C0][i] = laws::cutoffCents(at(laws::BoxCutoff, x[laws::LfoCutoff], 1023)) + v.keyCents;
        const int32_t lfoRes = int32_t(at(laws::BoxResonance, x[laws::LfoResonance], 127));
        p.f[DAMP][i] = laws::filterDamping(lfoRes) * mod.resonanceScale;
        if (p.plan.filter == Filter::LowPole || p.plan.filter == Filter::Band) {
            p.f[OFS][i] = laws::filterOffsetCents(v.element[FilType], at(laws::BoxCutoff, x[laws::LfoCutoff], 1023), lfoRes);
            const float topCents = float(1200.0 * std::log2(double(mod.filterTopHz) / 440.0));
            p.f[TOPC][i] = (v.element[FilType] == 3 && mod.filterTopHz == float(laws::kTopHz)) ? laws::sectionTopCents(v.element[FilType], lfoRes) : topCents;
        }
        v.filterMoves = true;
    }
    if (v.plfo & 1 << laws::LfoLevel) v.level = v.levelRest * laws::levelGain(int32_t(at(laws::BoxLevel, x[laws::LfoLevel], 127)));
    if (v.plfo & 1 << laws::LfoPan) laws::balanceGains(int32_t(std::max(1.0f, std::min(127.0f, float(v.panRaw + panMoved) + x[laws::LfoPan]))), v.panL, v.panR);
    if (plfoCutoffOut) *plfoCutoffOut = x[laws::LfoCutoff];
    if (elfoSpeedOut) *elfoSpeedOut = x[laws::LfoElfoSpeed];
    return x[laws::LfoPitch];
}

// One voice's control step (`grid`: at a control frame; else the first piece of a voice started
// between two): the envelopes to this frame, the filter's cutoff, the pitch and the gains.
void Core::control(Pool& p, uint32_t i, bool grid) {
    VoiceScalar& v = p.v[i];
    if (v.steady && !v.dirty && !v.fresh) return;  // sustaining, nothing moving: nothing to do
    v.dirty = false;
    const bool fresh = v.fresh;
    v.fresh = false;
    if (grid || fresh) {
        if (grid && v.starve == 1) {  // its stream is late: shed now, counted (Core::streamSheds)
            v.starve = 2;
            streamSheds_.fetch_add(1, std::memory_order_relaxed);
            if (v.amp.stage != AmpEnv::Done) fadeFast(p, i);
        }
        const ModelConfig& mod = slot_[v.slot].model;
        if (grid) {
            ampAdvance(v.amp, clock_ - 1, sr_, mod);
            if (v.pedalRelease && !v.releasing && v.amp.stage == AmpEnv::Sustain) releaseLayer(p, i, pedalIndex(v, pedal_[v.channel]));
            float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
            ampFields(v.amp, f, int(i));
        }
        // the cents envelopes at this frame (a voice started between control frames reads its hold level)
        const float fc = grid ? centsAdvance(v.feg, clock_, sr_) : float(v.feg.cents);
        const float pc = grid ? centsAdvance(v.peg, clock_, sr_) : float(v.peg.cents);
        // the controller boxes (the element's switch for each), in raw steps or cents from the bases
        // (a voice moved before its sound's offsets went back to zero is put back too: mods stays set)
        const Compiled* snd = v.mods ? sound_[v.sound] : nullptr;
        int32_t panMoved = 0;
        if (snd) {
            int32_t step[laws::kLiveDests];
            for (int k = 0; k < laws::kLiveDests; ++k) step[k] = offset_[v.sound][k];
            // the element level offset (the Element 1-32 Level parameters): a kit's keys past the 32nd have none
            const size_t el = size_t(reinterpret_cast<const Element*>(v.element) - snd->element);  // v.element is its Element's v
            if (el < kMaxElements) step[laws::BoxLevel] += elementOffset_[v.sound][el];
            const int16_t* e = v.element;
            for (uint32_t b = 0; b < snd->boxes; ++b) {
                const Compiled::Box& x = snd->box[b];
                if (x.dest >= laws::kLiveDests || !e[boxSwParam(x.number)]) continue;
                float o = (laws::boxCurveAt(x.curve, boxSourceOf(v.sound, v.channel, x.src)) + x.off - 1024.0f) * x.ratio * 0.125f;
                o = std::max(-8192.0f, std::min(8192.0f, o));
                step[x.dest] += int32_t(o * float(laws::kBoxSpan[x.dest]) / 8192.0f);  // each box toward zero
            }
            if (snd->keyBoxes) {
                const float kp = laws::boxSource(int(std::lround(slot_[v.slot].keyPressure * 127.0f)));
                for (uint32_t b = 0; b < snd->keyBoxes; ++b) {
                    const Compiled::KeyBox& x = snd->keyBox[b];
                    if (x.dest >= laws::kLiveDests || !e[KeyBoxSw1 + x.number]) continue;
                    float o = (laws::boxCurveAt(x.curve, kp) + x.off - 1024.0f) * x.ratio * 0.125f;
                    o = std::max(-8192.0f, std::min(8192.0f, o));
                    step[x.dest] += int32_t(o * float(laws::kBoxSpan[x.dest]) / 8192.0f);
                }
            }
            bool changed = false;
            for (int k = 0; k < laws::kLiveDests; ++k) {
                const int16_t m = int16_t(std::max<int32_t>(-laws::kBoxSpan[k], std::min<int32_t>(laws::kBoxSpan[k], step[k])));
                changed |= m != v.moved[k]; v.moved[k] = m;
            }
            if (changed || fresh) {
                auto at = [&](int k, int hi) {
                    const int b = k == laws::BoxCutoff ? std::max(0, std::min(1023, int(v.base[k]) + 8 * partOffset_[v.sound][PartOffCutoff])) : int(v.base[k]);
                    return std::max(0, std::min(hi, b + v.moved[k]));
                };
                if (p.plan.filter != Filter::Thru) {
                    const int32_t boxRes = at(laws::BoxResonance, 127);
                    p.f[C0][i] = laws::cutoffCents(float(at(laws::BoxCutoff, 1023))) + v.keyCents;
                    p.f[DAMP][i] = laws::filterDamping(boxRes) * mod.resonanceScale;
                    if (p.plan.filter == Filter::LowPole || p.plan.filter == Filter::Band) {
                        p.f[OFS][i] = laws::filterOffsetCents(v.element[FilType], float(at(laws::BoxCutoff, 1023)), boxRes);
                        const float topCents = float(1200.0 * std::log2(double(mod.filterTopHz) / 440.0));
                        p.f[TOPC][i] = (v.element[FilType] == 3 && mod.filterTopHz == float(laws::kTopHz)) ? laws::sectionTopCents(v.element[FilType], boxRes) : topCents;
                    }
                    v.filterMoves = true;
                    if (p.plan.filter == Filter::LowHigh || p.plan.filter == Filter::PoleHigh)
                        designHigh(p, i, laws::filterCutoffHz(at(laws::BoxHpf, 1023), v.hpfCents), rate_, double(mod.filterTopHz));
                }
                v.level = v.levelRest * laws::levelGain(at(laws::BoxLevel, 127));
                if (v.releasing) v.quiet = quietLevel(p, i);
            }
            if (snd->panBox || offsetOn_[v.sound]) {
                panMoved = noteOnSteps(*snd, v.element, v.sound, v.channel, laws::BoxPan, slot_[v.slot].keyPressure);
                if (!(v.plfo & 1 << laws::LfoPan))
                    laws::balanceGains(std::max(1, std::min(127, int(v.panRaw) + panMoved)), v.panL, v.panR);
            }
        }
        // the part LFO: the sound's oscillator at this frame through the element's slots, in raw steps added to the moved
        // parameters before their limits (cents for the pitch)
        float lfoCents = 0, lfoGain = 1, plfoCutoff = 0, plfoElfoSpeed = 0;
        if (v.plfo) lfoCents += partLfo(p, i, panMoved, &plfoCutoff, &plfoElfoSpeed);
        // the element LFO (reference mode): a triangle at 4.848 Hz from note-on, falling from zero
        float oP = 0, oA = 0, oF = 0;
        if (snd && (v.lfoPitchRatio != 0 || v.lfoAmpRatio != 0)) {
            const float c = laws::boxSource(int(std::lround(wheel_[v.channel] * 127.0f))) * 0.125f;
            oP = c * (v.lfoPitchRatio == 127 ? 128.0f : v.lfoPitchRatio); oA = c * (v.lfoAmpRatio == 127 ? 128.0f : v.lfoAmpRatio);
        }
        if (snd && (snd->elfoBoxes || offsetOn_[v.sound])) {
            oP += float(offset_[v.sound][laws::BoxElfoPitch]); oA += float(offset_[v.sound][laws::BoxElfoAmp]);
            for (uint32_t b = 0; b < snd->boxes; ++b) {
                const Compiled::Box& x = snd->box[b];
                if ((x.dest != laws::BoxElfoPitch && x.dest != laws::BoxElfoAmp) || !v.element[boxSwParam(x.number)]) continue;
                const float o = std::max(-8192.0f, std::min(8192.0f, (laws::boxCurveAt(x.curve, boxSourceOf(v.sound, v.channel, x.src)) + x.off - 1024.0f) * x.ratio * 0.125f));
                (x.dest == laws::BoxElfoPitch ? oP : oA) += o;
            }
            if (snd->keyBoxes) {
                const float kp = laws::boxSource(int(std::lround(slot_[v.slot].keyPressure * 127.0f)));
                for (uint32_t b = 0; b < snd->keyBoxes; ++b) {
                    const Compiled::KeyBox& x = snd->keyBox[b];
                    if ((x.dest != laws::BoxElfoPitch && x.dest != laws::BoxElfoAmp) || !v.element[KeyBoxSw1 + x.number]) continue;
                    const float o = std::max(-8192.0f, std::min(8192.0f, (laws::boxCurveAt(x.curve, kp) + x.off - 1024.0f) * x.ratio * 0.125f));
                    (x.dest == laws::BoxElfoPitch ? oP : oA) += o;
                }
            }
        }
        if (snd && (snd->elfoFilterBox || offsetOn_[v.sound]))
            oF = float(noteOnSteps(*snd, v.element, v.sound, v.channel, laws::BoxElfoFilter, slot_[v.slot].keyPressure));
        const bool elfoSpeedMod = (v.plfo & 1 << laws::LfoElfoSpeed) != 0 || (snd && (snd->elfoSpeedBox || offsetOn_[v.sound]));
        if (oP > 32 || oA > 0 || oF != 0) {
            oP = std::min(8192.0f, oP); oA = std::min(8192.0f, oA);
            float ph;
            if (elfoSpeedMod) {
                const float sp = plfoElfoSpeed + (snd ? float(noteOnSteps(*snd, v.element, v.sound, v.channel, laws::BoxElfoSpeed, slot_[v.slot].keyPressure)) : 0.0f);
                const float hz = laws::elfoSpeedHz(mod.elfoHz, sp);
                if (grid && !fresh && hz > 0.0f) {
                    const float next = p.f[ELFO_PH][i] + float(kSub) * hz / float(sr_);
                    p.f[ELFO_PH][i] = next - std::floor(next);
                }
                ph = p.f[ELFO_PH][i];
            } else {
                const double cycles = double(clock_ - v.start) * double(mod.elfoHz) / sr_;
                ph = float(cycles - std::floor(cycles));
            }
            const float w = ph < 0.25f ? -4.0f * ph : (ph < 0.75f ? 4.0f * ph - 2.0f : 4.0f - 4.0f * ph);
            if (oP > 32) lfoCents += 0.5f * laws::elfoPitchDepthCents(oP) * w;
            if (oA > 0) {
                const float amp = laws::elfoAmpDepthDb(oA);  // measured: negative net oA plays no modulation (and cancels positive boxes)
                lfoGain = std::pow(10.0f, -amp * 2.0f * std::min(ph, 1.0f - ph) / 20.0f);
            }
            if (oF != 0 && p.plan.filter != Filter::Thru) {
                const float b = float(std::max(0, std::min(1023, int(v.base[laws::BoxCutoff]) + 8 * partOffset_[v.sound][PartOffCutoff])));
                p.f[C0][i] = laws::cutoffCents(std::max(0.0f, std::min(1023.0f, b + float(v.moved[laws::BoxCutoff]) + plfoCutoff + oF * w))) + v.keyCents;
                v.filterMoves = true;
            }
        } else if (snd && (snd->elfoFilterBox || offsetOn_[v.sound]) && p.plan.filter != Filter::Thru && !(v.plfo & (1 << laws::LfoCutoff | 1 << laws::LfoResonance))) {
            const float b = float(std::max(0, std::min(1023, int(v.base[laws::BoxCutoff]) + 8 * partOffset_[v.sound][PartOffCutoff])));
            p.f[C0][i] = laws::cutoffCents(std::max(0.0f, std::min(1023.0f, b + float(v.moved[laws::BoxCutoff])))) + v.keyCents;
            v.filterMoves = true;
        }
        if (p.plan.filter != Filter::Thru && fc != v.curCents) {
            v.curCents = fc;
            p.f[CENTS][i] = fc;
            v.filterMoves = true;
        }
        // pitch: the envelope, the LFO and the bend
        const float bend = bend_[v.channel];
        const Compiled* s = sound_[v.sound];
        const float bendCents = s ? (bend >= 0 ? bend * s->bendUp : -bend * s->bendDown) * 100.0f : 0.0f;
        const float partPitch = snd && (snd->partPitchBox || offsetOn_[v.sound]) ? float(noteOnSteps(*snd, nullptr, v.sound, v.channel, laws::BoxPartPitch, slot_[v.slot].keyPressure)) : 0.0f;
        float pitch = pc + lfoCents + bendCents + partPitch + float(v.moved[laws::BoxCoarse] + v.moved[laws::BoxFine]);
        // portamento: the glide's cents less a step at each tick of the engine's glide clock since the voice started
        if (p.f[GLO][i] != 0) {
            const double tick = double(mod.glideTickSeconds) * sr_;
            const float left = std::fabs(p.f[GLO][i]) - p.f[GLS][i] * float(std::floor(double(clock_) / tick) - std::floor(double(v.start) / tick));
            if (left > 0) pitch += std::copysign(left, p.f[GLO][i]);
            else p.f[GLO][i] = 0;
        }
        if (pitch != v.curPitch || fresh) {
            v.curPitch = pitch;
            const double target = std::min(v.baseStep * std::exp2(double(pitch) / 1200.0), kMaxStep);
            const int64_t t = int64_t(std::llround(target * 4294967296.0));
            // the kernel for this transposition (at 44.1 kHz), the nearest of the bank's cutoffs
            const int k = int(std::lround((1.0 - laws::kernelCutoff(target * sr_ / laws::kReferenceRate)) / 0.05));
            p.kernel[i] = std::max(0, std::min(kKernelBank - 1, k)) * kKernelFloats;
            if (fresh) { p.step[i] = t; p.dstep[i] = 0; }
            else p.dstep[i] = (t - p.step[i]) / kSub;
        } else p.dstep[i] = 0;
        // gains
        const float common = v.level * v.volume * v.soundGain * lfoGain * (mod.inverted ? -1.0f : 1.0f);
        const float tl = common * v.panL * v.soundPanL, tr = common * v.panR * v.soundPanR;
        if (fresh) { p.f[GL][i] = tl; p.f[GR][i] = tr; p.f[DGL][i] = p.f[DGR][i] = 0; }
        else {
            p.f[DGL][i] = (tl - p.f[GL][i]) * (1.0f / kSub);
            p.f[DGR][i] = (tr - p.f[GR][i]) * (1.0f / kSub);
        }
        // steady: the next control steps would change nothing until an event marks the voice dirty
        v.steady = grid && v.amp.stage == AmpEnv::Sustain && !v.feg.moving() && !v.peg.moving() && lfoCents == 0 && lfoGain == 1 && oP <= 32 && oA <= 0 && oF == 0 && !v.plfo
                && p.f[DGL][i] == 0 && p.f[DGR][i] == 0 && p.dstep[i] == 0 && p.f[GLO][i] == 0;
    }
}

void Core::render(float* L, float* R, uint32_t frames, uint32_t from) {
    if (!pendingSlots_ && !live_) { clock_ += frames; beat_ += double(frames) * tempo_ / (60.0 * sr_); return; }  // the rest cost: nothing more than this when silent
    float* l[kOutputs]; float* r[kOutputs];
    for (uint32_t b = 0; b < kOutputs; ++b) l[b] = L, r[b] = R;
    render(l, r, frames, from);
}

void Core::render(float* const* L, float* const* R, uint32_t frames, uint32_t from) {
    uint32_t done = 0;
    if (!pendingSlots_ && !live_) { clock_ += frames; beat_ += double(frames) * tempo_ / (60.0 * sr_); return; }
    // routed: the outputs differ, and a pool has voices off bus 0 (voices start only between calls)
    bool split = false;
    for (uint32_t b = 1; b < kOutputs; ++b) split |= L[b] != L[0] || R[b] != R[0];
    bool routed[2 * kFilters] = {};
    auto scan = [&] {
        for (uint64_t m = activePools_; m; m &= m - 1) {
            const int k = ctz64(m);
            for (uint32_t i = 0; i < pool_[k].n && !routed[k]; ++i) routed[k] = pool_[k].v[i].bus != 0;
        }
    };
    if (split) scan();
    float* outL[kOutputs]; float* outR[kOutputs];
    scratch_.outL = outL; scratch_.outR = outR;
    FtzScope ftz;
    while (done < frames) {
        const uint32_t phase = (from + done) % kSub;
        const bool grid = phase == 0;
        uint32_t n = std::min<uint32_t>(kSub - phase, frames - done);
        if (pendingSlots_) {  // a held-back layer starts on its own frame: the piece ends there
            const int64_t next = startPending_();
            if (next - clock_ < int64_t(n)) n = uint32_t(next - clock_);
            if (split) scan();  // a layer started here may play off bus 0
        }
        if (split) for (uint32_t b = 0; b < kOutputs; ++b) outL[b] = L[b] + done, outR[b] = R[b] + done;
        vf accL[kSub], accR[kSub];
        for (uint32_t s = 0; s < n; ++s) accL[s] = accR[s] = splat(0.f);
        for (uint64_t m = activePools_; m; m &= m - 1) {
            Pool& p = pool_[ctz64(m)];
            // control: snap the gain ramps of the last step, then each voice
            for (uint32_t i = 0; i < p.n; ++i) {
                VoiceScalar& v = p.v[i];
                if (grid || v.fresh) control(p, i, grid);
            }
            // the filter's coefficients for the lanes whose cutoff moved
            if (p.plan.filter != Filter::Thru)
                for (uint32_t o = 0; o < p.n; o += W) {
                    bool moved = false;
                    for (uint32_t j = o; j < o + W && j < p.n; ++j) { moved |= p.v[j].filterMoves; p.v[j].filterMoves = false; }
                    if (!moved) continue;
                    const Filter f = p.plan.filter;
                    if (f == Filter::PoleHigh) designPole(Lane{&p, int(o)}, rate_);
                    else if (f == Filter::LowLow || f == Filter::LowPole || f == Filter::Band || isDualFilter(f)) designBoth(f, Lane{&p, int(o)}, rate_);
                    else design(Lane{&p, int(o)}, rate_);
                }
            const int c = p.plan.channels == 2 ? 1 : 0;
            kKernels[routed[&p - pool_]][c][interp_ == Interp::Sinc ? 1 : 0][int(p.plan.filter)](p, scratch_, int(n), accL, accR);
        }
        for (uint32_t s = 0; s < n; ++s) { L[0][done + s] += hsum(accL[s]); R[0][done + s] += hsum(accR[s]); }
        if (stealLeft_) {
            const uint32_t take = std::min<uint32_t>(n, stealLeft_);
            const uint32_t off = kSub - stealLeft_;
            for (uint32_t b = 0; b < kOutputs; ++b)
                for (uint32_t s = 0; s < take; ++s) {
                    L[b][done + s] += stealBuf_[b][0][off + s];
                    R[b][done + s] += stealBuf_[b][1][off + s];
                    stealBuf_[b][0][off + s] = stealBuf_[b][1][off + s] = 0.0f;
                }
            stealLeft_ = uint8_t(stealLeft_ - take);
            if (!stealLeft_) --live_;
        }
        clock_ += n;
        beat_ += double(n) * tempo_ / (60.0 * sr_);
        done += n;
        reap_();
    }
}

void Core::reap_() {
    for (uint64_t m = activePools_; m; m &= m - 1) {
        const int k = ctz64(m);
        Pool& p = pool_[k];
        for (uint32_t i = p.n; i-- > 0;) {
            VoiceScalar& v = p.v[i];
            if (v.releaseAt && clock_ >= v.releaseAt && !v.releasing) { v.releaseAt = 0; releaseLayer(p, i, v.releaseBase); }
            bool gone = v.ended || (v.releasing && !v.pedalRelease && v.amp.stage == AmpEnv::Release && v.amp.gain < v.quiet);
            if (!gone && (v.amp.stage == AmpEnv::Done || v.amp.stage == AmpEnv::Fade)) {
                ampAdvance(v.amp, clock_ - 1, sr_, slot_[v.slot].model);
                gone = v.amp.stage == AmpEnv::Done;
            }
            if (!gone) continue;
            // the filter and the element EQ ring on past the envelope: a voice still heard fades out first, 6 dB a piece (the
            // gains after the filter ramp to it at each control step), its source standing still
            if ((p.plan.filter != Filter::Thru || v.eq) && !v.cut && std::max(std::fabs(p.f[GL][i]), std::fabs(p.f[GR][i])) * 32768.0f > 1.5849e-5f) {  // -96 dBFS, the source at full scale
                if (v.amp.stage != AmpEnv::Done) {
                    ampEnter(v.amp, AmpEnv::Done, sr_, slot_[v.slot].model);
                    float* f[5] = {p.f[G], p.f[M], p.f[A], p.f[LO], p.f[HI]};
                    ampFields(v.amp, f, int(i));
                }
                v.level *= 0.5f; v.levelRest *= 0.5f;
                v.baseStep = 0; p.step[i] = p.dstep[i] = 0;  // no reads past the guard frames after a one-shot's end
                v.dirty = true; v.steady = false;
                continue;
            }
            Slot& sl = slot_[v.slot];
            for (int q = 0; q < sl.layers; ++q)
                if (sl.pool[q] == k && sl.id[q] == v.id) {
                    sl.pool[q] = sl.pool[sl.layers - 1]; sl.id[q] = sl.id[sl.layers - 1]; --sl.layers;
                    break;
                }
            if (!sl.layers && !sl.pending && !sl.monoHeld) sl.on = false;
            free_(p, i);
        }
    }
}

uint32_t Core::voiceCount() const { uint32_t n = 0; for (const auto& s : slot_) n += s.on; return n; }
uint32_t Core::elementVoices() const { uint32_t n = 0; for (const auto& p : pool_) n += p.n; return n; }
uint32_t Core::maxPoolVoices(uint32_t* pool) const {
    uint32_t best = 0, bi = 0;
    for (uint32_t k = 0; k < 2 * kFilters; ++k)
        if (pool_[k].n > best) { best = pool_[k].n; bi = k; }
    if (pool) *pool = bi;
    return best;
}

VoiceState Core::voice(uint32_t v) const {
    if (v >= kMaxVoices || !slot_[v].on) return {false, false, 0, 0};
    const Slot& sl = slot_[v];
    bool releasing = true; float level = 0; uint64_t age = 0;
    for (int k = 0; k < sl.layers; ++k) {
        const Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i)
            if (p.v[i].id == sl.id[k]) {
                releasing &= p.v[i].releasing;
                level = std::max(level, std::fabs(p.f[G][i]) * p.v[i].volume);
                age = uint64_t(clock_ - p.v[i].start);
            }
    }
    return {true, releasing, level, age};
}

VoiceOutput Core::output(uint32_t v) const {
    if (v >= kMaxVoices || !slot_[v].on) return {0, 0};
    const Slot& sl = slot_[v];
    VoiceOutput o{0, 0};
    for (int k = 0; k < sl.layers; ++k) {
        const Pool& p = pool_[sl.pool[k]];
        for (uint32_t i = 0; i < p.n; ++i)
            if (p.v[i].id == sl.id[k]) {
                ++o.layers;
                o.gain = std::max(o.gain, std::fabs(p.f[G][i]) * p.v[i].level * 32768.0f * p.v[i].volume * p.v[i].soundGain);  // level is per 16-bit sample value
            }
    }
    return o;
}

}  // namespace pcm
