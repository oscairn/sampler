// SPDX-License-Identifier: AGPL-3.0-or-later
#include "measured.h"
#include "laws.h"
#include <algorithm>
#include <cmath>

namespace pcm {
namespace laws {

float filterReleaseFactor(int32_t index) noexcept
{
    // Measured (docs/acceptance.md (d)): releases at 48-104 from +4800 cents, the reference's time
    // against 1.5 x the decay table's: 1.0 at indices 8k (48 0.98, 64 0.995, 72, 80, 88, 96, 104 within
    // 1 %), 0.9875 at 8k+2 (82, 90), 0.973 at 8k+4 (76, 84, 92, 100 within 0.3 %), 0.9525 at 8k+6 (86).
    // shortcut: the odd places are interpolated, not measured
    static constexpr float place[8] = { 1.0f, 0.994f, 0.9875f, 0.98f, 0.973f, 0.963f, 0.9525f, 0.976f };
    return place[std::max<int32_t>(0, index) % 8];
}

int32_t partVelocity2048(int velocity, int32_t depth, int32_t offset) noexcept
{
    // Fitted to 18 depth / offset pairs at 11 velocities each through the element law at sensitivity +32
    // (factor 1): rms 0.057 dB, at most 0.16 dB over 150 notes; the gate cases at sensitivity +63 (14
    // pairs) agree at every velocity
    const int64_t moved = int64_t(scale2048(velocity)) * scale2048(depth) / 1024 + 2 * (int64_t(scale2048(offset)) - 1024);
    return int32_t(std::max<int64_t>(0, std::min<int64_t>(2047, moved)));
}

int velocityFrom2048(int32_t s) noexcept
{
    // the highest step at or below (measured: 1023 plays an element limited to velocities 1-63)
    int v = s <= 1024 ? s / 16 : 64 + int((int64_t(s) - 1024) * 63 / 1023);
    while (v < 127 && scale2048(v + 1) <= s) ++v;
    while (v > 0 && scale2048(v) > s) --v;
    return std::max(1, std::min(127, v));
}

float kernelCutoff(double r) noexcept
{
    // Above the root: the cutoff of this engine's 8-tap kernel whose response best fits the reference's
    // at each measured transposition (saw source loops, harmonics to the source's Nyquist; docs/acceptance.md
    // (f)); linear between; from 2.0 (12 semitones, also measured at 24) the narrowest, 0.05, where an 8-tap
    // kernel is all window. At and below the root the 1.0 kernel (measured through the pitch bend 1-12
    // semitones down: the reference's response is the same at every step and the 1.0 kernel fits it).
    static constexpr double at[7] = { 1.0, 1.059, 1.122, 1.335, 1.498, 1.888, 2.0 };
    static constexpr double cut[7] = { 1.0, 0.88, 0.78, 0.495, 0.33, 0.08, 0.05 };
    if (r <= 1.0)
        return 1.0f;
    if (r >= at[6])
        return static_cast<float>(cut[6]);
    int i = 1;
    while (r > at[i])
        ++i;
    return static_cast<float>(cut[i - 1] + (cut[i] - cut[i - 1]) * (r - at[i - 1]) / (at[i] - at[i - 1]));
}

double eqHz(int raw) noexcept
{
    // Fitted per take (batches X, Z and S, rounds 3-4; every take within 0.05 dB rms of its model): the peak's
    // frequency and both shelves' read one table (the peak and the high shelf agree within 0.02 % at every
    // raw value both were measured at); the raw value's low 8 bits index it (300 plays as 44, 511 as 255)
    static constexpr double pt[][2] = {
        { 0, 14.1 }, { 30, 31.3 }, { 44, 47.6 }, { 46, 49.9 }, { 54, 62.2 }, { 62, 79.4 }, { 70, 96.4 }, { 78, 117.7 },
        { 83, 139.2 }, { 86, 151.9 }, { 91, 173.3 }, { 94, 186.1 }, { 99, 207.4 }, { 100, 211.8 }, { 102, 221.9 },
        { 107, 264.7 }, { 110, 290.2 }, { 115, 332.9 }, { 118, 358.4 }, { 123, 401.3 }, { 126, 426.7 }, { 131, 502.0 },
        { 134, 553.1 }, { 139, 638.7 }, { 142, 689.7 }, { 147, 775.4 }, { 150, 826.3 }, { 155, 949.7 }, { 157, 1018.6 }, { 158, 1051.8 },
        { 163, 1223.7 }, { 166, 1325.6 }, { 171, 1498.1 }, { 174, 1599.7 }, { 179, 1793.5 }, { 182, 1998.1 },
        { 187, 2345.5 }, { 195, 2901.1 }, { 200, 3245.0 }, { 203, 3461.1 }, { 211, 4527.3 }, { 219, 5695.1 },
        { 220, 5849.9 }, { 227, 6906.2 }, { 231, 7765.5 }, { 235, 9078.8 }, { 239, 10521.0 }, { 241, 11258.0 }, { 243, 12106.0 },
        { 247, 13940.0 }, { 251, 16268.0 }, { 255, 19794.6 } };
    constexpr int n = int(sizeof pt / sizeof pt[0]);
    const double x = raw & 255;
    int i = 1;
    while (i < n - 1 && x > pt[i][0])
        ++i;
    const double t = (x - pt[i - 1][0]) / (pt[i][0] - pt[i - 1][0]);
    return std::exp(std::log(pt[i - 1][1]) + t * (std::log(pt[i][1]) - std::log(pt[i - 1][1])));
}

double eqPeakQ(int raw) noexcept
{
    // raw 0, 8, 20, 31 at 212 Hz, 1 kHz and 5.8 kHz: 0.701, 1.400, 3.945, 10.22 (the law 0.7, 1.4, 3.96, 10.27)
    return 0.7 * std::exp2(raw / 8.0);
}

bool elementEq(int type, int q, int f1, int g1, int f2, int g2, double sr, Biquad& out) noexcept
{
    out = Biquad{};
    if ((type != 0 && type != 1) || sr <= 0)
        return false;
    constexpr double pi = 3.14159265358979323846;
    const double G1 = std::pow(10.0, (g1 - 64) * 0.375 / 20.0), G2 = std::pow(10.0, (g2 - 64) * 0.375 / 20.0);
    // a band's coefficient: 2 sin(pi F / rate) (at the host's rate the same Hz; kept below 2)
    auto coef = [&](double hz) { return 2.0 * std::sin(pi * std::min(hz, 0.49 * sr) / sr); };
    double b[3], a[3];
    if (type == 1) {
        if (g1 == 64)
            return false;
        // the peak (measured: every take of 36 within 0.05 dB rms): the poles of a state-variable section at
        // f = 2 sin(pi F / rate), damping d = 1 / Q, so a1 = f^2 + f d - 2, a2 = 1 - f d; the zeros make the
        // response 1 at DC and at the Nyquist frequency with the gain G at the centre: a boost has
        // b = (1 + f d (G - 1) / 2, a1, 1 - f d (G + 1) / 2) over a = (1, a1, 1 - f d); a cut is the boost of
        // 1 / G inverted (the same in dB)
        // near the top of the range the reference replaces the frequency by a lower one that depends on Q
        // (measured at Q raw 0, 4, 8, 12, 16, 20, 25, 31, frequency raw 187-255 every 4: past a threshold the
        // peak sits at that Q's own frequency, every raw value alike); between the measured Q values both
        // log-linear in Q (inferred)
        static constexpr double qs[8] = { 0, 4, 8, 12, 16, 20, 25, 31 };
        static constexpr double above[8] = { 3955, 7318, 9773, 11281, 12990, 15061, 17948, 17941 };  // the brackets' geometric middle
        static constexpr double to[8] = { 3735.6, 6516.1, 8665.2, 10342.0, 11649.7, 12663.3, 13615.0, 14380.5 };
        int k = 1;
        while (k < 7 && q > qs[k])
            ++k;
        const double u = (std::max(0, std::min(31, q)) - qs[k - 1]) / (qs[k] - qs[k - 1]);
        const double limit = std::exp(std::log(above[k - 1]) + u * (std::log(above[k]) - std::log(above[k - 1])));
        const double cap = std::exp(std::log(to[k - 1]) + u * (std::log(to[k]) - std::log(to[k - 1])));
        double hz = eqHz(f1);
        if (hz > limit)
            hz = cap;
        double f = coef(hz);
        const double d = 1.0 / eqPeakQ(q);
        // stability at any rate (the section needs f^2 + 2 f d < 4); the measured settings reach 3.96
        if (f * f + 2 * f * d > 3.98)
            f = std::sqrt(d * d + 3.98) - d;
        const double a1 = f * f + f * d - 2.0;
        const double G = G1 >= 1 ? G1 : 1.0 / G1;
        const double n0 = 1.0 + f * d * (G - 1.0) / 2.0, n2 = 1.0 - f * d * (G + 1.0) / 2.0, d2 = 1.0 - f * d;
        if (G1 >= 1) { b[0] = n0; b[1] = a1; b[2] = n2; a[0] = 1; a[1] = a1; a[2] = d2; }
        else { b[0] = 1; b[1] = a1; b[2] = d2; a[0] = n0; a[1] = a1; a[2] = n2; }
    } else {
        if (g1 == 64 && g2 == 64)
            return false;
        // first-order shelves through the bilinear transform at K = 1.006 x 2 sin(pi F / rate) (measured: the
        // shelves' corners read the peak's table through that factor at every raw value, 0.6 %); the boost's
        // pole and the cut's zero sit at the corner; the high shelf's frequency stays within raw 131-241
        auto shelf = [](double K, double G, bool low, double* s) {
            if (low) { if (G >= 1) { s[0] = 1 + K * G; s[1] = K * G - 1; s[2] = 1 + K; s[3] = K - 1; }
                       else { s[0] = 1 + K; s[1] = K - 1; s[2] = 1 + K / G; s[3] = K / G - 1; } }
            else { if (G >= 1) { s[0] = G + K; s[1] = K - G; s[2] = 1 + K; s[3] = K - 1; }
                   else { s[0] = 1 + K; s[1] = K - 1; s[2] = 1 / G + K; s[3] = K - 1 / G; } }
        };
        double lo[4], hi[4];
        shelf(1.006 * coef(eqHz(f1)), G1, true, lo);
        shelf(1.006 * coef(eqHz(std::max(131, std::min(241, f2)))), G2, false, hi);
        b[0] = lo[0] * hi[0]; b[1] = lo[0] * hi[1] + lo[1] * hi[0]; b[2] = lo[1] * hi[1];
        a[0] = lo[2] * hi[2]; a[1] = lo[2] * hi[3] + lo[3] * hi[2]; a[2] = lo[3] * hi[3];
    }
    out.b0 = b[0] / a[0]; out.b1 = b[1] / a[0]; out.b2 = b[2] / a[0]; out.a1 = a[1] / a[0]; out.a2 = a[2] / a[0];
    return true;
}

// Measured on sines (round 5, batch B): a box from knob 1 on the element LFO's pitch or amplitude depth at ratios 8, 16, 32, 63 and stored values
// 16-1023; the depth is one function of o = c x ratio / 8 whatever the ratio (and the source: the mod wheel at 32, 64,
// 96, 127 through ratios 16, 32, 63 plays the knob's depth at the same o within 0.3 %); peak to peak by zero crossings
// (pitch) and the demodulated envelope (amplitude). Between the knots log-linear (pitch), linear (amplitude). The
// reference's depths come in steps (0.92 cent, about 0.3 dB at small depths); the knots keep its values.
namespace {
float knots(const float* o, const float* y, int n, float x, bool logy) noexcept
{
    if (x <= o[0]) return y[0];
    for (int k = 1; k < n; ++k)
        if (x <= o[k]) {
            const float u = (x - o[k - 1]) / (o[k] - o[k - 1]);
            if (logy && y[k - 1] > 0) return y[k - 1] * std::pow(y[k] / y[k - 1], u);
            return y[k - 1] + (y[k] - y[k - 1]) * u;
        }
    return y[n - 1];
}
}  // namespace

float elfoPitchDepthCents(float x) noexcept
{
    static const float o[] = { 32, 64, 128, 256, 512, 1008, 1024, 1536, 2016, 2048, 3072, 4092, 6048, 8056, 8192 };
    static const float y[] = { 0, 4.61f, 4.61f, 5.53f, 6.45f, 8.30f, 9.22f, 12.91f, 17.52f, 18.44f, 35.97f, 71.95f, 263.86f, 1047.3f, 1146 };
    return x <= 32 ? 0.0f : knots(o, y, int(sizeof o / sizeof o[0]), x, true);  // 8192: one more step of the last doubling (inferred)
}

float elfoAmpDepthDb(float x) noexcept
{
    static const float o[] = { 0, 256, 512, 768, 1024, 1536, 2048, 3072, 4092, 6048, 8056, 8192 };
    static const float y[] = { 0, 0.8f, 1.5f, 2.2f, 2.56f, 4.04f, 5.14f, 8.45f, 12.13f, 23.17f, 82.46f, 83 };
    return knots(o, y, int(sizeof o / sizeof o[0]), std::max(0.0f, x), false);
}

float elfoSpeedHz(float baseHz, float steps) noexcept
{
    if (steps <= -60.0f || baseHz <= 0.0f) return 0.0f;
    if (steps == 0.0f) return baseHz;
    // Measured on box 63 (w=32 -> +31 steps: 1.774x, w=64 -> +63 steps: 5.281x) and part LFO destination 69
    // (depth 64 -> +64 steps: 5.49x, -64 steps: frozen at 0 Hz).
    static const float s[] = { -60.0f, 0.0f, 31.0f, 63.0f, 128.0f };
    static const float m[] = { 0.0f, 1.0f, 1.774f, 5.281f, 20.0f };
    return baseHz * knots(s, m, int(sizeof s / sizeof s[0]), steps, false);
}

// Measured on white noise through type 0 at cutoff 512 (round 5, batch A: three settings of break points and offsets,
// twelve keys each, every note matched against static cutoffs in 2-step increments): 3.125 index steps an offset unit,
// linear between the break points; rms 8.4 index steps over 28 notes (worst 22), the notes past index 900 (the table's
// top) and the keys 12, 24 and 108 (the transposed noise too narrow to match) left out.
float cutoffScalingSteps(const int16_t* k, const int16_t* o, int key) noexcept
{
    float off = o[0];
    if (key >= k[3]) off = o[3];
    else
        for (int i = 0; i < 3; ++i)
            if (key >= k[i] && key < k[i + 1]) off = o[i] + float(o[i + 1] - o[i]) * float(key - k[i]) / float(k[i + 1] - k[i]);
    return 3.125f * off;
}

// Measured at every raw value (round 5, batches I and J: a sine an octave below and above centre 60, cents a key from the
// pitches): whole cents within 0.013, up and down alike within 0.022; the centre note keeps its pitch (also checked at
// centres 48 and 72, keys 36-84, within 1 cent at 3,840 cents).
float pitchKeyFollowCents(int raw) noexcept
{
    static const int16_t t[128] = {
        -200, -199, -198, -197, -196, -195, -194, -193, -192, -191, -190, -185, -180, -175, -170, -165,
        -160, -155, -150, -145, -140, -135, -130, -125, -120, -115, -110, -105, -104, -103, -102, -101,
        -100, -99, -98, -97, -96, -95, -90, -85, -80, -75, -70, -65, -60, -55, -50, -45,
        -40, -35, -30, -25, -20, -15, -10, -9, -8, -7, -6, -5, -4, -3, -2, -1,
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20, 25, 30, 35,
        40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 96, 97, 98, 99,
        100, 101, 102, 103, 104, 105, 110, 115, 120, 125, 130, 135, 140, 145, 150, 155,
        160, 165, 170, 175, 180, 185, 190, 192, 193, 194, 195, 196, 197, 198, 199, 200,
    };
    return float(t[raw < 0 ? 0 : raw > 127 ? 127 : raw]);
}

int resonanceAtVelocity(int resonance, int s, int v) noexcept
{
    // 12 settings (bases 0-127, sensitivities -64 to +63) at 7 velocities against the reference's own static resonances:
    // rms 0.58 steps, at most 1.7 (round 5 batch A, round 6 batch L)
    if (s == 0) return resonance;
    const int k = s >= 63 ? 64 : s < 0 ? -s : s;
    const float drop = float(k) * float(s > 0 ? 127 - v : v - 1) / 126.0f;
    return std::max(0, std::min(127, resonance - int(std::lround(drop))));
}

float pitchVelocityCents(int s, int v) noexcept
{
    // 10 sensitivities (-64 to +63) at 7 velocities on a sine: rms 0.29 cents, at most 0.7 (round 5 batch A, round 6 batch L)
    return float(v) * float(s >= 63 ? 64 : s) * (1200.0f / 8192.0f);
}

float randomPitchCents(int depth, uint32_t draw) noexcept
{
    // 40 notes at each of depths 16, 32, 64, 127 on a sine: every pitch on the 18.75-cent grid, the extremes at +-3, 7, 15, 31
    // steps, spread as uniform (standard deviations 31 / 80 / 153 / 337 cents against 37 / 75 / 162 / 336)
    const int k = (std::max(1, depth) - 1) / 4;
    return 18.75f * float(int((draw & 0xffffffu) % uint32_t(2 * k + 1)) - k);
}

int randomPanSteps(int depth, uint8_t draw) noexcept
{
    // the measured law (data/measurements/random-pan-2026-12-04): the depth picks one
    // of 32 distributions of whole raw steps, each 256 weights (kPanWeight[row][k]: the weight of +k and of -k, k 0..63),
    // and the draw byte falls in them in the order 0, +1, -1, +2, -2, ...
    static const uint8_t kPanRow[128] = {0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 9, 9, 9, 9, 10, 10, 10, 11, 11, 11, 11, 12, 12, 12, 12, 13, 13, 13, 13, 14, 14, 14, 14, 15, 15, 15, 15, 16, 16, 16, 16, 17, 17, 17, 17, 18, 18, 18, 18, 18, 19, 19, 19, 19, 20, 20, 20, 20, 20, 21, 21, 21, 21, 22, 22, 22, 22, 22, 23, 23, 23, 23, 23, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 26, 26, 26, 26, 26, 27, 27, 27, 27, 27, 28, 28, 28, 28, 28, 29, 29, 29, 29, 29, 29, 30, 30, 30, 30, 31};
    static const uint8_t kPanWeight[32][64] = {
        {196, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {100, 62, 15, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {56, 49, 31, 14, 5, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {40, 37, 29, 20, 12, 6, 3, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {30, 29, 25, 20, 15, 10, 7, 4, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {26, 24, 22, 19, 15, 12, 9, 6, 4, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {20, 20, 19, 17, 15, 12, 10, 8, 6, 4, 3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {18, 18, 17, 16, 14, 12, 10, 8, 7, 5, 4, 3, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {16, 15, 15, 14, 13, 12, 10, 9, 7, 6, 5, 4, 3, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {14, 13, 13, 12, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {12, 12, 12, 11, 11, 10, 9, 9, 8, 7, 6, 5, 4, 4, 3, 3, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {12, 11, 11, 10, 10, 10, 9, 8, 8, 7, 6, 5, 5, 4, 4, 3, 2, 2, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {10, 10, 10, 9, 9, 9, 8, 8, 7, 7, 6, 6, 5, 4, 4, 4, 3, 3, 2, 2, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {10, 9, 9, 9, 8, 8, 8, 7, 7, 7, 6, 6, 5, 5, 4, 4, 3, 3, 3, 2, 2, 2, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {8, 8, 8, 8, 8, 8, 7, 7, 7, 6, 6, 6, 5, 5, 4, 4, 4, 4, 3, 3, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {8, 8, 8, 7, 7, 7, 7, 7, 6, 6, 6, 5, 5, 5, 4, 4, 4, 4, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {8, 7, 7, 7, 7, 7, 6, 6, 6, 6, 6, 5, 5, 5, 4, 4, 4, 4, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {8, 7, 7, 6, 6, 6, 6, 6, 6, 6, 5, 5, 5, 5, 4, 4, 4, 4, 3, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 6, 6, 6, 6, 6, 6, 6, 6, 5, 5, 5, 5, 5, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 6, 6, 6, 6, 6, 5, 5, 5, 5, 5, 5, 5, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 6, 6, 5, 5, 5, 5, 5, 5, 5, 5, 5, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 5, 5, 5, 5, 5, 5, 5, 5, 5, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 5, 5, 5, 5, 5, 5, 5, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 5, 5, 5, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {6, 5, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
        {4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0},
        {4, 4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0},
        {4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0},
        {4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0},
        {4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1},
    };
    if (depth <= 0) return 0;
    const uint8_t* w = kPanWeight[kPanRow[std::min(depth, 127)]];
    int sum = w[0];
    if (draw < sum) return 0;
    for (int k = 1; k < 64; ++k) {
        if (draw < (sum += w[k])) return k;
        if (draw < (sum += w[k])) return -k;
    }
    return 0;  // every distribution's weights sum to 256: not reached
}

int alternatePanSteps(int depth, int side) noexcept
{
    // measured (data/measurements/alternate-pan-2026-12-04): whole raw pan steps, the depth's own number of them except
    // +63 (the top), which moves 64 (from element pan 32 to 96); `side` 1 the other side
    const int steps = depth >= 63 ? 64 : depth;
    return side ? -steps : steps;
}

float hpfKeyCents(int kf, int key) noexcept
{
    // the cutoff's key follow law, about key 60: measured on white noise (type 4, the high-pass at 400, key follow 0, 32, 96,
    // 127 against 64 at keys 24, 48, 60, 72, 96; round 5, batch A): rms 0.60 dB over 262 half-octave bands within 40 dB
    return float(kf - 64) * 3.125f * float(key - 60);
}

float boxSource(int v) noexcept
{
    // measured through the fine tune at 17 wheel values and the coarse tune at 6 (every one within 0.1 cent;
    // 64 plays as 512, not 516)
    v = std::max(0, std::min(127, v));
    // above 64 in whole steps, truncated (a box of +63 on the part LFO's depth, 128 steps a full box: wheel 80 / 96 / 112 play
    // depths 78 / 94 / 110, not the 79 / 95 / 111 of the exact quotient; round 6, batch N)
    return v <= 64 ? 8.0f * float(v) : float(512 + (v - 64) * 512 / 63);
}

// Measured through the fine tune at ratio +63 (round 5, batch A): knob 1 stored at 0, 64, 256, 511, 512, 768, 1000,
// 1023 and knob 8 at 768 play as c = the raw value, but 1023 plays as 1024 (as a ratio of +127 plays +128: a coarse box
// of +64 at knob 256, 512, 1000, 1022, 1023 gives 600, 1200, 2343, 2395, 2400 cents within 0.05; batch F); the ribbon by CC 16 at
// 17 values as the controllers' map (within 0.1 cent); switches 1 and 2 by CC 86 / 87 as that map too (0 and 127: off
// and on, 0 and 1024)
float controlSource(int src, float x) noexcept
{
    if (src == 6)
        return boxSource(int(std::lround(x * 127.0f)));
    if (src == 16 || src == 17)
        return x >= 0.5f ? 1024.0f : 0.0f;
    const float k = std::round(x * 1023.0f);
    return k >= 1023.0f ? 1024.0f : k;
}

namespace {
struct Curve { uint8_t type, p1, p2; int16_t y[128]; };
// Bank 0, measured at the wheel's 128 values (curves.inc), straight between them. They replace eight 17-point tables (type 0
// with parameter 0, 2 and 8 measured here through the fine tune, +-5 of 1024; 6, 9, 10 and two of type 2 the analog engine's),
// which the 128-point readings match at those points within 5 of 1024 (up to 11 for the analog engine's, whose points sat at its
// old source map's values); between them the old straight lines were off by up to 225.
const Curve kCurveTab[] = {
#include "curves.inc"
};
}  // namespace

int boxCurve(int bank, int type, int p1, int p2) noexcept
{
    if (bank == 0 && type == 0 && p1 == 5)
        return 0;  // linear (measured)
    for (int i = 0; bank == 0 && i < int(sizeof kCurveTab / sizeof kCurveTab[0]); ++i) {
        const Curve& c = kCurveTab[i];
        if (c.type == type && c.p1 == p1 && (type != 2 || c.p2 == p2))
            return i + 1;
    }
    return -1;
}

float boxCurveAt(int curve, float c) noexcept
{
    if (curve <= 0)
        return c;
    const int16_t* y = kCurveTab[curve - 1].y;
    // the wheel value at or below c (boxSource's inverse), then straight to the next
    int v = std::max(0, std::min(126, int(c <= 512.0f ? c * 0.125f : 64.0f + (c - 512.0f) * (63.0f / 512.0f))));
    if (v < 126 && c >= boxSource(v + 1))
        ++v;
    const float x0 = boxSource(v), u = std::max(0.0f, std::min(1.0f, (c - x0) / (boxSource(v + 1) - x0)));
    return float(y[v]) + float(y[v + 1] - y[v]) * u;
}

// Spans, measured with the mod wheel against static settings (docs/acceptance.md (l), (m)): cutoff 1024 index steps (the
// wheel at 127 through ratio +8 and at 64 through one and three +1 boxes land on the static index 448, not 447; round 5,
// batch F), resonance and element level 128 (level: 16 boxes at
// four element levels, rms 0.32 dB), coarse 2400 cents and fine 100 cents (whole cents, within 0.1 cent),
// the high-pass cutoff 1024 (one take within 2 steps; inferred from the cutoff's); the filter envelope's depth 64 (raw
// depth steps: the wheel at 64 and 127 through a ratio +32 box, a note each, sound as the static depths +16 and +32
// within 0.01 dB in every octave band; a held note does not follow the box: read at note-on; round 5, batch A)
// the amplitude envelope's attack and release 128 index steps (a box from knob 1, one note a take: release slopes and
// attack times equal to the static index's at 12 of 14 settings, the other two analysis failures on the fastest releases;
// the release read at the note-off (the wheel moved during the hold), the attack at note-on (inferred))
// the part LFO's slot 1 depth 128 depth steps (the wheel through boxes of +32, +63, +127 and -32 at depths 0, 32 and 96:
// each box truncated toward zero, 45 wheel steps within 0.1 depth step of the law; round 6, batch N)
// the filter envelope's attack and decay 1 times 128 index steps (data/measurements/box-dest-81-82-2026-12-05: at base 32
// a ratio +16 box at wheel 64 and +32 at wheel 64 or +16 at 127 each move both times by their number of steps, the wheel
// at 0 nothing; read at note-on, the wheel set before each note)
// the amplitude envelope's decay 1 and decay 2 times (76 and 77) and the filter envelope's decay 2 time (83) 128 index
// steps, read at note-on, and the filter envelope's release time (84) 128 index steps, read at the note-off
// (read as 81 and 82 are, see measured.h; no takes show the span yet)
// Additional measured spans: 52 portamento time 128 (raw steps, note-on), 53 mono/poly 128 (0 mono / 1 poly, note-on/off),
// 54 part pitch 8192 cents (1 cent per box unit, live), 56 part LFO speed 64 (raw steps 0..63, live), 58/59 part LFO slot 2/3
// depth 128 (raw depth steps, live, same as 57), 61 element pan 128 (raw pan steps, live), 63 element LFO speed 128
// (raw speed steps into elfoSpeedHz, live), 66 element LFO filter modulation depth 128 (cutoff index steps, live).
// 62 element key-on delay time 128 (raw time steps 0..127, note-on, unmeasured directly) and 69 element pitch envelope
// depth 64 (raw depth steps -64..+63, note-on, matching 79 FEG depth, unmeasured directly).
// Measured on the reference (2026-12-20, docs/acceptance.md (l)): 70-73 element PEG hold/attack/decay 1/decay 2 times
// and 80 element FEG hold time 128 index steps (read at note-on, clamped 0..127), 74 element PEG release time 128 index
// steps (read at note-off, clamped 0..127).
const int16_t kBoxSpan[kBoxDests] = { 1024, 128, 128, 2400, 100, 1024, 64, 8192, 8192, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 8192, 64, 128, 128, 128, 128, 128, 128, 64, 128, 128, 128, 128, 128, 128 };

int boxDest(int ref) noexcept
{
    switch (ref) {
    case 52: return BoxPortaTime;
    case 53: return BoxMonoPoly;
    case 54: return BoxPartPitch;
    case 56: return BoxLfoSpeed;
    case 57: return BoxLfoDepth1;
    case 58: return BoxLfoDepth2;
    case 59: return BoxLfoDepth3;
    case 60: return BoxLevel;
    case 61: return BoxPan;
    case 62: return BoxKeyOnDelay;
    case 63: return BoxElfoSpeed;
    case 64: return BoxElfoPitch;
    case 65: return BoxElfoAmp;
    case 66: return BoxElfoFilter;
    case 67: return BoxCoarse;
    case 68: return BoxFine;
    case 69: return BoxPegDepth;
    case 70: return BoxPegHold;     // element PEG hold time, index steps (note-on, clamped 0..127)
    case 71: return BoxPegAttack;   // element PEG attack time, index steps (note-on, clamped 0..127)
    case 72: return BoxPegDecay1;   // element PEG decay 1 time, index steps (note-on, clamped 0..127)
    case 73: return BoxPegDecay2;   // element PEG decay 2 time, index steps (note-on, clamped 0..127)
    case 74: return BoxPegRelease;  // element PEG release time, index steps (note-off, clamped 0..127)
    case 75: return BoxAegAttack;
    case 76: return BoxAegDecay1;   // the amplitude envelope's decay 1 time, index steps (the reference clamps the sum to 0..127)
    case 77: return BoxAegDecay2;   // and its decay 2 time, the same
    case 78: return BoxAegRelease;
    case 79: return BoxFegDepth;
    case 80: return BoxFegHold;     // element FEG hold time, index steps (note-on, clamped 0..127)
    case 81: return BoxFegAttack;   // the filter envelope's attack time, index steps (the reference clamps the sum to -128..127)
    case 82: return BoxFegDecay1;   // and its decay 1 time, the same
    case 83: return BoxFegDecay2;   // the filter envelope's decay 2 time, the same as 81 and 82
    case 84: return BoxFegRelease;  // and its release time, the same steps read at the note-off (as 78)
    case 85: return BoxCutoff;
    case 86: return BoxResonance;
    case 87: return BoxHpf;
    default: return -1;
    }
}

int keyBoxDest(int ref) noexcept
{
    switch (ref) {
    case 1: return BoxPartPitch;
    case 2: return BoxLevel;
    case 3: return BoxPan;
    case 4: return BoxElfoSpeed;
    case 5: return BoxElfoPitch;
    case 6: return BoxElfoAmp;
    case 7: return BoxElfoFilter;
    case 8: return BoxFine;
    case 9: return BoxCutoff;
    case 10: return BoxResonance;
    case 11: return BoxHpf;
    default: return -1;
    }
}

// ---- the part LFO (docs/acceptance.md (p)) ----
int lfoDest(int ref) noexcept
{
    // element level (64), pitch (65), cutoff (66), resonance (67), pan (68), element LFO speed (69);
    // destinations 0-23 and 32-55 are host-owned insertion effect parameters.
    return ref >= 64 && ref <= 69 ? ref - 64 : -1;
}

float partLfoHz(int speed) noexcept
{
    // Measured (round 6, batch K): speeds 2-31 by a saw's resets over 6-70 s takes, 32-63 by a triangle's zero crossings
    // (round 5, batch D): one exponential, doubling every 8.026 steps, within 0.7 % at 19 speeds; speed 1 a 565 s cycle (a
    // saw rising 0.199 cents a second over 68 s), speed 0 no motion
    if (speed <= 0) return 0.0f;
    if (speed == 1) return 0.00177f;
    return std::exp2(-4.26258f + 0.124591f * float(speed));
}

float tempoNoteBeats(int raw) noexcept
{
    // The reference's tempo-sync note-length list (values 5-24): 16th, 8th/3, 16th., 8th, 4th/3,
    // 8th., 4th, 2nd/3, 4th., 2nd, Whole/3, 2nd., 4thX4, 4thX5, 4thX6, 4thX7, 4thX8, 4thX16, 4thX32, 4thX64, in beats
    // (quarter notes). Below 5 reads as 5. Verified on the reference at 120 BPM (5, 8, 11, 14, 17, and 0/4 clamping to 5).
    static const float beats[20] = {0.25f, 1.0f / 3, 0.375f, 0.5f, 2.0f / 3, 0.75f, 1, 4.0f / 3, 1.5f, 2, 8.0f / 3, 3, 4, 5, 6, 7, 8, 16, 32, 64};
    return beats[std::max(5, std::min(24, raw)) - 5];
}

float partLfoTempoRate(int raw) noexcept
{
    return 1.0f / tempoNoteBeats(raw);
}

float partLfoRandomSpeedMul(int depth, uint32_t& state) noexcept
{
    if (depth <= 0) return 1.0f;
    state = state * 1664525u + 1013904223u;
    const float u = float((state >> 8) & 0xffffu) * (2.0f / 65535.0f) - 1.0f;
    const float d = std::min(127, depth) / 127.0f;
    return std::max(0.05f, 1.0f + u * d);
}

float partLfoTime(int raw) noexcept
{
    // one law for the delay, fade in, hold and fade out (round 6, batch M: a square at 6.5 Hz; delays and holds every 8 / 16
    // steps, fades every 16): 0.017476 x 2^(raw / 13.635) s, within 4 % at 40-120 (11 points) and 0.02 s below
    return raw <= 0 ? 0.0f : 0.017476f * std::exp2(float(raw) / 13.635f);
}

float partLfoEnvelope(float t, float delay, float fadeIn, float hold, float fadeOut) noexcept
{
    constexpr float kFloorDb = -26.0f;
    if (t < delay) return 0.0f;
    t -= delay;
    if (t < fadeIn) return std::pow(10.0f, kFloorDb * (1.0f - t / fadeIn) / 20.0f);
    t -= fadeIn;
    if (hold < 0.0f || t < hold) return 1.0f;
    t -= hold;
    return t < fadeOut ? std::pow(10.0f, kFloorDb * (t / fadeOut) / 20.0f) : 0.0f;
}

float partLfoDepth(int dest, int depth) noexcept
{
    depth = std::max(0, std::min(127, depth));
    if (dest == LfoPitch) {
        // cents of the wave's full swing (a bipolar wave +-, a unipolar one 0..): whole cents measured every 4 steps on a
        // square's plateaus (round 6, batch K: 33 depths, each plateau within 0.1 cent of whole), linear between
        static const int16_t knot[33] = {0, 6, 7, 9, 10, 13, 16, 19, 23, 29, 35, 42, 51, 62, 76, 92, 112,
                                         136, 166, 201, 244, 297, 360, 438, 531, 646, 785, 953, 1158, 1406, 1708, 2074, 2400};
        if (depth >= 124) return 2074.0f + (2400.0f - 2074.0f) * float(depth - 124) / 3.0f;
        const int k = depth / 4;
        return float(knot[k]) + float(knot[k + 1] - knot[k]) * float(depth % 4) / 4.0f;
    }
    switch (dest) {
    case LfoLevel: return float(depth);         // level steps (a square at 17 depths: within 0.8 step, the level's grid)
    case LfoCutoff: return 8.0f * float(depth);  // index steps (a square on white noise at 8 depths: 128, 256, 380 / 364)
    case LfoPan: {
        // raw pan steps, saturating: a square's far side at 8 depths on the balance law's grid (within 0.23 dB): 34, 50,
        // 57, 61, 62 at 16-80, the far side silent from 96; linear between
        static const int8_t knot[8] = {0, 34, 50, 57, 61, 62, 63, 63};
        const int k = depth / 16;
        return k >= 7 ? 63.0f : float(knot[k]) + float(knot[k + 1] - knot[k]) * float(depth % 16) / 16.0f;
    }
    case LfoResonance: return 0.5f * float(depth);  // raw resonance steps (measured: d=16 +-8, d=32 +-16, d=48 +-24)
    case LfoElfoSpeed: return float(depth);         // raw element LFO speed steps into elfoSpeedHz (measured at d=64)
    default: return 0.0f;
    }
}

float partLfoWave(int wave, double phase, const int8_t* steps, int cycle, int slope, uint32_t seed) noexcept
{
    const double fl = std::floor(phase);
    const float p = float(phase - fl);
    switch (wave) {
    case 0: return p < 0.25f ? 4.0f * p : p < 0.75f ? 2.0f - 4.0f * p : 4.0f * p - 4.0f;  // triangle, from zero rising
    case 1: return p < 0.5f ? 2.0f * p : 2.0f - 2.0f * p;                                  // triangle+: 0..1
    case 2: return p;                                                                      // saw up: 0..1
    case 3: return -p;                                                                     // saw down: 0..-1
    case 4: case 5: case 6: case 7: case 8: {                                              // squares: duty 1/4..3/4
        static const float duty[5] = {0.25f, 1.0f / 3.0f, 0.5f, 2.0f / 3.0f, 0.75f};
        return p < duty[wave - 4] ? 1.0f : -1.0f;
    }
    case 9: {                                                                              // trapezoid: twice the triangle, clipped
        const float t = p < 0.25f ? 4.0f * p : p < 0.75f ? 2.0f - 4.0f * p : 4.0f * p - 4.0f;
        return std::max(-1.0f, std::min(1.0f, 2.0f * t));
    }
    case 10: case 11: {  // sample and hold: a value a cycle, uniform within -1..1; S/H 2 holds 0 on about half the cycles
        uint32_t h = uint32_t(int64_t(fl)) * 0x9e3779b1u ^ seed;
        h ^= h >> 15; h *= 0x2c1b3c6du; h ^= h >> 12; h *= 0x297a2d39u; h ^= h >> 15;
        if (wave == 11 && (h & 1)) return 0.0f;
        return float(h >> 8) * (2.0f / 16777216.0f) - 1.0f;
    }
    default: {  // user: its steps, each to the next by a straight line where the slope says (up, down or both), else held
        auto at = [&](int k) { return steps[k] >= 63 ? 1.0f : float(steps[k]) / 64.0f; };  // +63 plays as +64
        const int n = std::max(1, cycle);
        const float x = p * float(n);
        const int k = std::min(n - 1, int(x));
        const float a = at(k), b = at((k + 1) % n);
        const bool ramp = slope == 3 || (slope == 1 && b > a) || (slope == 2 && b < a);
        return ramp ? a + (b - a) * (x - float(k)) : a;
    }
    }
}


// ---- portamento ----
namespace {
// the portamento tables: the rate index of each time 0-127, and each index's rate (measured: 1.2775
// units a cent a second, docs/acceptance.md (w))
constexpr uint8_t kGlideIndex[128] = {
    122, 119, 118, 118, 118, 118, 117, 117, 117, 116, 116, 116, 115, 115, 114, 114, 114, 113, 113, 112, 112, 112, 111, 111,
    110, 110, 109, 109, 108, 108, 107, 107, 106, 106, 105, 104, 104, 103, 103, 102, 101, 101, 100, 99, 99, 98, 97, 96, 96, 95,
    94, 93, 92, 92, 91, 90, 89, 88, 87, 86, 85, 84, 83, 82, 81, 80, 78, 77, 76, 75, 73, 72, 71, 69, 68, 66, 65, 64, 63, 61, 60,
    58, 57, 55, 54, 52, 51, 49, 48, 47, 45, 44, 42, 41, 40, 39, 37, 36, 35, 33, 32, 31, 30, 28, 27, 26, 25, 24, 22, 21, 20, 19,
    17, 16, 15, 14, 13, 11, 10, 9, 8, 6, 5, 4, 3, 2, 1, 0};
constexpr int32_t kGlideRate[128] = {
    15, 39, 53, 67, 80, 94, 108, 123, 138, 155, 171, 189, 207, 226, 246, 266, 287, 310, 333, 357, 382, 408, 434, 462, 491,
    521, 552, 583, 616, 650, 685, 722, 759, 797, 837, 877, 919, 962, 1006, 1052, 1098, 1146, 1195, 1245, 1296, 1348, 1402,
    1457, 1513, 1570, 1628, 1688, 1748, 1810, 1873, 1937, 2002, 2068, 2135, 2204, 2274, 2343, 2415, 2487, 2560, 2714, 2797,
    2883, 2974, 3069, 3169, 3274, 3384, 3500, 3621, 3750, 3885, 4027, 4177, 4335, 4503, 4680, 4867, 5065, 5276, 5499, 5736,
    5988, 6257, 6543, 6849, 7176, 7525, 7900, 8302, 8734, 9199, 9701, 10244, 10831, 11469, 12162, 12917, 13743, 14647,
    15642, 16738, 17951, 19298, 20800, 22482, 24375, 26519, 28959, 31758, 34992, 38764, 43210, 48515, 54938, 62858, 72849,
    85828, 103382, 128561, 168301, 244379, 768000};
}  // namespace

int portamentoIndex(int time, int timeMode, double cents) noexcept {
    const int r = kGlideIndex[std::max(0, std::min(127, time))];
    if (timeMode != 1 && timeMode != 3) return r;
    const double want = double(kGlideRate[r]) * std::fabs(cents) / 1200.0;
    if (want <= kGlideRate[0]) return 0;
    if (want >= kGlideRate[127]) return 127;
    int i = 1;
    while (kGlideRate[i] < want) ++i;
    return want - kGlideRate[i - 1] < kGlideRate[i] - want ? i - 1 : i;  // the nearer (a tie: the faster)
}

double portamentoCentsPerSecond(int index) noexcept { return kGlideRate[std::max(0, std::min(127, index))] / 1.2775; }

int scalingPanSteps(int depth, int key) noexcept
{
    if (!depth || key == 60) return 0;
    const int d = depth >= 63 ? 64 : depth;
    return (d * (key - 60)) / (key > 60 ? 36 : 32);
}

float detuneCents(int raw) noexcept
{
    if (!raw) return 0.0f;
    const int d = raw >= 127 ? 128 : raw;
    return float((d * 50) / 128);
}

float fineKeyFollowCents(int fineRaw, int sens, int key) noexcept
{
    if (!fineRaw || !sens || key == 60) return 0.0f;
    const int s = sens >= 63 ? 64 : sens;
    const int f = (fineRaw * 100) / 64;  // element fine tune in cents, truncated toward zero
    return float((f * s * (key - 60)) / 4096);
}

float microTuningCents(int scale, int root, int key) noexcept
{
    if (scale <= 0 || scale > 12) return 0.0f;
    // Preset micro tuning scales 1-5 (Pure Major, Pure Minor, Werckmeister, Kirnberger, Valloti & Young) with
    // root C: cents off equal temperament for each pitch class, A kept at 0 (measured on the reference, within 1 cent;
    // a root rotates the table while keeping A at 0).
    static const float kTuning[5][12] = {
        {15.7f, -13.1f, 19.4f, 31.4f, 2.6f, 13.8f, -14.9f, 17.4f, -11.1f, 0.0f, 33.6f, 4.5f},
        {15.6f, 49.0f, 19.4f, 31.5f, 2.5f, 13.5f, 47.1f, 17.3f, 29.2f, 0.0f, 33.6f, 4.3f},
        {11.5f, 1.5f, 3.8f, 5.8f, 1.8f, 9.8f, -0.2f, 7.9f, 3.8f, 0.0f, 7.9f, 3.8f},
        {10.5f, 0.5f, 3.8f, 4.6f, -4.0f, 8.3f, -0.1f, 6.7f, 2.7f, 0.0f, 6.8f, -2.1f},
        {5.8f, -0.2f, 1.9f, 3.9f, -0.9f, 7.5f, -2.1f, 4.9f, 1.6f, 0.0f, 5.8f, -4.0f},
    };
    // Scale 9 (Indian): root-free cents off equal temperament for each pitch class.
    static const float kIndian[12] = {
        0.0f, -99.7f, -16.9f, -116.6f, -58.6f, 33.8f, -65.8f, -14.5f, -114.8f, -28.7f, -128.9f, -25.8f,
    };
    const int r = std::max(0, std::min(11, root));
    auto rel = [r](int k) { int m = (k - r) % 12; return m < 0 ? m + 12 : m; };
    if (scale >= 1 && scale <= 5) {
        const float* t = kTuning[scale - 1];
        return t[rel(key)] - t[rel(69)];
    }
    if (scale == 6) return 50.0f;
    if (scale == 7) return 50.0f * float(72 - key);
    if (scale == 8) return 75.0f * float(64 - key);
    if (scale == 9) { int m = key % 12; return kIndian[m < 0 ? m + 12 : m]; }
    // Scales 10-12 (Arabic 1-3): quarter-tone flat pitch classes relative to root, A kept at 0.
    auto arabic = [scale](int c) {
        if (scale == 10) return (c == 6 || c == 11) ? -50.0f : 0.0f;
        if (scale == 11) return (c == 4 || c == 11) ? -50.0f : 0.0f;
        return (c == 6) ? -50.0f : 0.0f;
    };
    return arabic(rel(key)) - arabic(rel(69));
}

}  // namespace laws
}  // namespace pcm
