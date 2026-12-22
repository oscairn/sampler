// SPDX-License-Identifier: AGPL-3.0-or-later
// The core's own tests, linked directly (no plugin): the sound format, the coverage report, the laws
// against the fork's documented values, and voices rendered against independent computations of the
// fork's segment shapes, loops, sample-accurate starts and the control grid.
#include <cfenv>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

#include "../../core/laws.h"
#include "../../core/measured.h"
#include "../../core/pcore.h"

using namespace pcm;

static int failures = 0;
#define CHECK(c) do { if (!(c)) { ++failures; std::printf("  %s:%d: CHECK(%s) failed\n", __FILE__, __LINE__, #c); } } while (0)
#define NEAR(a, b, tol) do { const double x_ = (a), y_ = (b); if (!(std::fabs(x_ - y_) <= (tol))) { ++failures; std::printf("  %s:%d: %s = %.9g, want %.9g (+-%g)\n", __FILE__, __LINE__, #a, x_, y_, double(tol)); } } while (0)

static const char* kPad =
    "oscairn-sampler-sound/0\n"
    "sample a/one.flac\n"
    "sample b/two two.flac\n"
    "element ampeg_attack=30 ampeg_decay2=127 ampeg_release=127 fil_type=0 fil_cutoff=244 fil_resonance=6 fileg_decay1=0 "
    "fileg_decay2=59 fileg_release=86 fileg_attack_level=128 fileg_release_level=126 fileg_depth=52 fileg_veldepth=39\n"
    "region key=0-33 vel=1-127 root=30 tune=9.38 pan=-100 element=0 sample=0 loop=544-93904\n"
    "region key=101-127 vel=1-127 root=108 tune=1.56 level=-7.12 element=0 sample=1 loop=58-6112\n";

// ---- the sound format ----
// Version 1: waveform ids, elements that name one (no samples or regions needed), and their refusals; the expansion.
static void soundFormatV1() {
    std::unique_ptr<SoundData> a(new SoundData), b(new SoundData), x(new SoundData);
    char err[256] = {};
    const std::string w0(64, 'a'), w1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const std::string id = "sample:" + std::string(64, '5');
    const std::string text = "oscairn-sampler-sound/1\nsample " + id + "\nwaveform " + w0 + "\nwaveform " + w1 +
                             "\nelement waveform=2 key_lo=10 key_hi=20 vel_lo=5 vel_hi=6 coarse=-48 fine=63\nelement\nregion key=0-127 vel=1-127 root=60 element=1 sample=0\n";
    CHECK(readText(text.c_str(), *a, err, sizeof err));
    CHECK(a->waveforms == 2 && a->waveform[1][0] == 0x01 && a->waveform[1][31] == 0xef && a->element[0].v[Waveform] == 2 && a->element[0].v[Coarse] == -48);
    std::vector<uint8_t> blob(writeBlob(*a, nullptr, 0));
    writeBlob(*a, blob.data(), blob.size());
    CHECK(blob[4] == 1 && readBlob(blob.data(), blob.size(), *b, err, sizeof err) && *a == *b);
    std::vector<char> t(writeText(*a, nullptr, 0) + 1);
    writeText(*a, t.data(), t.size());
    const std::string want = text.substr(0, text.find('\n') + 1) + "sample " + id + "\nwaveform " + w0 + "\nwaveform " + w1 +
                             "\nelement waveform=2 key_lo=10 key_hi=20 vel_lo=5 vel_hi=6 coarse=-48 fine=63\nelement\nregion key=0-127 vel=1-127 root=60 element=1 sample=0\n";
    CHECK(want == t.data());
    if (want != t.data()) std::printf("  wrote:\n%s", t.data());
    int accepted = 0;
    for (size_t i = 0; i < blob.size(); ++i) { std::vector<uint8_t> y = blob; y[i] ^= 0x41; accepted += readBlob(y.data(), y.size(), *x, err, sizeof err); }
    for (size_t n = 0; n < blob.size(); ++n) accepted += readBlob(blob.data(), n, *x, err, sizeof err);
    CHECK(accepted == 0);
    // every element on a waveform: no sample, no region
    const std::string bare = "oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement waveform=1\n";
    CHECK(readText(bare.c_str(), *a, err, sizeof err) && a->samples == 0 && a->regions == 0);
    blob.assign(writeBlob(*a, nullptr, 0), 0);
    writeBlob(*a, blob.data(), blob.size());
    CHECK(readBlob(blob.data(), blob.size(), *b, err, sizeof err) && *a == *b);
    const std::string refused[][2] = {
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nsample x.flac\nelement waveform=1\n", "line 3"},       // a path in v1
        {"oscairn-sampler-sound/1\nsample " + id + "\nwaveform " + w0 + "\nelement waveform=1\nregion element=0 sample=0\n", "waveform and regions"},
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement waveform=1 key_lo=61 key_hi=60\n", "inverted"},
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement waveform=1 vel_lo=61 vel_hi=60\n", "inverted"},
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement waveform=2\n", "does not list"},
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement\n", "needs a region"},
        {"oscairn-sampler-sound/1\nwaveform " + w0.substr(1) + "g\nelement waveform=1\n", "line 2"},
        {"oscairn-sampler-sound/0\nwaveform " + w0 + "\nelement waveform=1\n", "line 2"},                        // not in v0
        {"oscairn-sampler-sound/1\nwaveform " + w0 + "\nelement waveform=1 coarse=49\n", "line 3"},
    };
    for (auto& r : refused) { CHECK(!readText(r[0].c_str(), *x, err, sizeof err)); if (!std::strstr(err, r[1].c_str())) { ++failures; std::printf("  error '%s' lacks '%s'\n", err, r[1].c_str()); } }
    // the blob refuses the same: an element with a waveform and a region
    CHECK(readText(text.c_str(), *a, err, sizeof err));
    a->region[0].element = 0;
    blob.assign(writeBlob(*a, nullptr, 0), 0);
    writeBlob(*a, blob.data(), blob.size());
    CHECK(!readBlob(blob.data(), blob.size(), *b, err, sizeof err) && std::strstr(err, "waveform and regions"));

    // expansion: banks at the waveform's ends reach key 0 and 127 (before the element's limits); coarse moves the key
    // map and joins the transpose; fine is added toward zero; empty ranges give nothing; direct samples stay first
    KeyBank kb[3] = {{20, 40, 1, 127, 30, -2, 0, 0, 500, -100, 10, 0, 0, 0, 0},
                     {41, 60, 1, 63, 50, 0, 1, 1, 0, 0, 0, 7, 9000, 100, 8000},
                     {41, 60, 64, 127, 50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}};
    const char* refs[2] = {"sample:1111111111111111111111111111111111111111111111111111111111111111", id.c_str()};
    WaveformData wd[2] = {{kb, 3, refs, 2}, {kb, 1, refs, 2}};
    CHECK(readText(text.c_str(), *a, err, sizeof err));
    a->element[0].v[KeyLo] = 0; a->element[0].v[KeyHi] = 127; a->element[0].v[VelLo] = 1; a->element[0].v[VelHi] = 50;
    a->element[0].v[Coarse] = 5; a->element[0].v[Fine] = -1;
    a->element[0].v[Waveform] = 1;
    CHECK(expand(*a, wd, *b, err, sizeof err));
    CHECK(b->regions == 3 && b->samples == 2 && !std::strcmp(b->ref[1], refs[0]));
    const Region &r1 = b->region[1], &r2 = b->region[2];
    CHECK(r1.element == 0 && r1.loKey == 0 && r1.hiKey == 35 && r1.root == 30 && r1.transpose == 3 && r1.tune == 500 - 100 && r1.level == -100 && r1.pan == 10 && r1.sample == 1);
    CHECK(r2.loKey == 36 && r2.hiKey == 127 && r2.hiVel == 50 && r2.loop == 1 && r2.loopStart == 93 && r2.loopEnd == 7993 && r2.start == 7 && r2.end == 9000 && r2.sample == 0);
    a->element[0].v[KeyHi] = 30; a->element[0].v[Fine] = 64 - 1;  // 98.4375 cents: 98
    CHECK(expand(*a, wd, *b, err, sizeof err) && b->regions == 2 && b->region[1].hiKey == 30 && b->region[1].tune == 500 + 9800);
    // more than 1,024 regions
    std::vector<KeyBank> many(1025, kb[2]);
    for (uint32_t i = 0; i < 1025; ++i) many[i].velLo = many[i].velHi = uint8_t(1 + i % 127);
    WaveformData big{many.data(), 1025, refs, 2};
    a->element[0].v[VelHi] = 127; a->element[0].v[KeyHi] = 127;
    a->regions = 0; a->element[1].v[Waveform] = 1;  // both elements on it: 2,050 regions
    CHECK(!expand(*a, &big, *b, err, sizeof err) && std::strstr(err, "1024"));
}

static void soundFormat() {
    std::unique_ptr<SoundData> a(new SoundData), b(new SoundData), c(new SoundData);
    char err[256] = {};
    CHECK(readText(kPad, *a, err, sizeof err));
    CHECK(a->samples == 2 && a->elements == 1 && a->regions == 2);
    CHECK(a->region[0].tune == 938 && a->region[0].pan == -10000 && a->region[1].level == -712 && a->region[0].loopEnd == 93904);
    CHECK(!std::strcmp(a->ref[1], "b/two two.flac"));
    // text -> blob -> parsed -> text: the same, byte for byte
    std::vector<uint8_t> blob(writeBlob(*a, nullptr, 0));
    CHECK(writeBlob(*a, blob.data(), blob.size()) == blob.size());
    CHECK(readBlob(blob.data(), blob.size(), *b, err, sizeof err));
    CHECK(*a == *b);
    std::vector<char> buf(writeText(*a, nullptr, 0) + 1);
    writeText(*a, buf.data(), buf.size());
    CHECK(readText(buf.data(), *c, err, sizeof err) && *c == *a);
    std::vector<char> buf2(buf.size());
    writeText(*c, buf2.data(), buf2.size());
    CHECK(buf == buf2);
    // every single-byte corruption and every truncation of the blob is refused (CRC, sizes, ranges)
    int accepted = 0;
    for (size_t i = 0; i < blob.size(); ++i) {
        std::vector<uint8_t> x = blob; x[i] ^= 0x41;
        accepted += readBlob(x.data(), x.size(), *c, err, sizeof err);
    }
    for (size_t n = 0; n < blob.size(); ++n) accepted += readBlob(blob.data(), n, *c, err, sizeof err);
    CHECK(accepted == 0);
    // the element EQ's gains take their whole range, -12 to +12 dB (raw 32-96)
    CHECK(readText("oscairn-sampler-sound/0\nsample s\nelement eq_gain1=32 eq_gain2=96\nregion element=0 sample=0\n", *c, err, sizeof err));
    // a blob from before the last part parameters were added (two fewer): read, those at their defaults
    {
        std::vector<uint8_t> old(blob.size() - 4);
        std::memcpy(old.data(), blob.data(), 16);  // magic, version, flags, total, crc, then the counts
        size_t at = 16;
        for (int k = 0; k < 3; ++k, at += 2) std::memcpy(&old[at], &blob[at], 2);
        const uint16_t parts = uint16_t(kPartParamCount - 2);
        std::memcpy(&old[at], &parts, 2);
        std::memcpy(&old[at + 2], &blob[at + 2], size_t(parts) * 2);
        std::memcpy(&old[at + 2 + size_t(parts) * 2], &blob[at + 2 + size_t(kPartParamCount) * 2], blob.size() - (at + 2 + size_t(kPartParamCount) * 2));
        const uint32_t total = uint32_t(old.size());
        std::memcpy(&old[8], &total, 4);
        uint32_t crc = 0xffffffffu;
        for (size_t i = 16; i < old.size(); ++i) { crc ^= old[i]; for (int k = 0; k < 8; ++k) crc = (crc >> 1) ^ (0xedb88320u & (0u - (crc & 1))); }
        crc = ~crc;
        std::memcpy(&old[12], &crc, 4);
        CHECK(readBlob(old.data(), old.size(), *c, err, sizeof err));
        if (!readBlob(old.data(), old.size(), *c, err, sizeof err)) std::printf("  %s\n", err);
        CHECK(*c == *a);
    }
    // a later version is refused with a reason
    std::vector<uint8_t> v = blob; v[4] = 2;
    CHECK(!readBlob(v.data(), v.size(), *c, err, sizeof err) && std::strstr(err, "version"));
    // text errors name their line
    const char* bad[][2] = {
        {"oscairn-sampler-sound/0\nsample x\nelement nope=1\nregion element=0 sample=0\n", "line 3"},
        {"oscairn-sampler-sound/0\nsample x\nelement fil_cutoff=1024\nregion element=0 sample=0\n", "line 3"},
        {"oscairn-sampler-sound/0\nsample x\nelement\nregion element=1 sample=0\n", "bad element"},
        {"oscairn-sampler-sound/0\nsample ../x\nelement\nregion element=0 sample=0\n", "line 2"},
        {"oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 key=5-4\n", "line 4"},
        {"oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 tune=1.234\n", "line 4"},
        {"oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 loop=10-10\n", "line 4"},
        {"oscairn-sampler-sound/1\n", "line 1"},
        {"oscairn-sampler-sound/0\nsample x\nelement\n", "region"},
    };
    for (auto& b2 : bad) { CHECK(!readText(b2[0], *c, err, sizeof err)); if (!std::strstr(err, b2[1])) { ++failures; std::printf("  error '%s' lacks '%s'\n", err, b2[1]); } }
    soundFormatV1();
}

// ---- coverage ----
static void coverage() {
    std::unique_ptr<SoundData> d(new SoundData);
    char err[256];
    CHECK(readText(kPad, *d, err, sizeof err));
    Gap g[16];
    CHECK(notCovered(*d, g, 16) == 0);  // the pads use only what the core covers
    d->element[0].v[FilType] = 12;  // two notch sections: now covered
    d->element[0].v[ElfoMode] = 1;
    d->region[1].loop = 0; d->region[1].loopStart = d->region[1].loopEnd = 0;  // a one-shot region: covered
    d->element[0].v[TriggerMode] = 2;   // key off: covered
    d->element[0].v[EqType] = 2;      // Boost6: a flat +6.02 dB
    d->element[0].v[HalfDamper] = 1;
    d->element[0].v[ElementConnection] = 2;  // to insertion B: the thru level (measured), covered
    uint32_t n = notCovered(*d, g, 16);
    CHECK(n == 1 && g[0].param == ElfoMode);
    d->element[0].v[TriggerMode] = 1;   // legato: covered in a poly part (it never plays) and in a mono one
    d->element[0].v[EqType] = 0; d->element[0].v[EqGain2] = 70;  // a 2-band EQ with gain: covered
    n = notCovered(*d, g, 16);
    CHECK(n == 1);
    d->part[PartMono] = 1;
    n = notCovered(*d, g, 16);
    CHECK(n == 1 && g[0].param == ElfoMode);  // mono mode is covered
    for (int ft = 0; ft <= 21; ++ft) {  // all filter types 0-21 covered (including dual Distance)
        d->element[0].v[FilType] = int16_t(ft);
        d->element[0].v[FilDistance] = 32;
        CHECK(notCovered(*d, g, 16) == 1 && g[0].param == ElfoMode);
    }
    d->element[0].v[ElfoMode] = 0;
    // Part LFO synth-internal destinations 64-69 and depth ratios are covered; host-owned insertion FX (e.g. 0) stay reported
    for (int dst = 64; dst <= 69; ++dst) {
        d->part[PartLfoDst1] = int16_t(dst); d->part[PartLfoDepth1] = 32;
        d->element[0].v[PlfoRatio1] = 64;
        CHECK(notCovered(*d, g, 16) == 0);
    }
    d->part[PartLfoDst1] = 0; d->part[PartLfoDepth1] = 32;
    CHECK(notCovered(*d, g, 16) == 1 && g[0].part && g[0].param == PartLfoDst1);
    d->part[PartLfoDst1] = d->part[PartLfoDst2] = d->part[PartLfoDst3] = 65;
    d->part[PartLfoDepth1] = 0;
    // Controller box destinations 52, 53, 54, 56, 57, 58, 59, 61, 63, 66 are covered; so is source 18 (a motion sequence lane);
    // source 22 (an envelope follower) stays reported
    for (int dst : {52, 53, 54, 56, 57, 58, 59, 61, 63, 66}) {
        d->part[PartBox1Src] = 1; d->part[PartBox1Dst] = int16_t(dst); d->part[PartBox1Ratio] = 32;
        CHECK(notCovered(*d, g, 16) == 0);
    }
    d->part[PartBox1Src] = 18;
    CHECK(notCovered(*d, g, 16) == 0);
    d->part[PartBox1Src] = 22;
    CHECK(notCovered(*d, g, 16) == 1 && g[0].part && g[0].param == PartBox1Src);
}

// docs/coverage.md agrees with notCovered(): every parameter id is named in a row of the element or
// part table; the ids of a row whose "implemented" column starts with "yes" are never reported, at any
// value, with the filter thru, type 0 or type 4; those of a row starting with "no" are reported at
// every value but the default in one of those settings. (Rows starting otherwise are partial.)
static void coverageTable() {
    FILE* f = std::fopen(PCM_SOURCE_DIR "/docs/coverage.md", "rb");
    CHECK(f != nullptr);
    if (!f) return;
    std::string doc;
    char buf[4096];
    for (size_t k; (k = std::fread(buf, 1, sizeof buf, f)) > 0;) doc.append(buf, k);
    std::fclose(f);
    struct Row { std::string table; char status; std::vector<std::string> ids; };  // status: y, n, p
    std::vector<Row> rows;
    std::string table;
    size_t at = 0;
    while (at < doc.size()) {
        size_t end = doc.find('\n', at);
        if (end == std::string::npos) end = doc.size();
        std::string line = doc.substr(at, end - at);
        at = end + 1;
        if (!line.empty() && line.back() == '\r') line.pop_back();  // a CRLF checkout (Windows)
        if (line.rfind("## ", 0) == 0) { table = line.substr(3); continue; }
        if ((table != "Element" && table != "Part") || line.rfind("| ", 0) != 0 || line.rfind("| parameter", 0) == 0) continue;
        // the implemented column: the third cell of the element table, the second of the part table (c: the bar before it)
        size_t c = 0;
        for (int k = 0; k < (table == "Element" ? 2 : 1) && c != std::string::npos; ++k) c = line.find('|', c + 1);
        if (c == std::string::npos) continue;
        const size_t ce = line.find('|', c + 1);
        std::string cell = line.substr(c + 1, ce - c - 1);
        while (!cell.empty() && cell[0] == ' ') cell.erase(0, 1);
        Row r{table, cell.rfind("yes", 0) == 0 ? 'y' : cell.rfind("no", 0) == 0 ? 'n' : 'p', {}};
        for (size_t q = cell.find('`'); q != std::string::npos; q = cell.find('`', q + 1)) {
            const size_t qe = cell.find('`', q + 1);
            if (qe == std::string::npos) break;
            std::string id = cell.substr(q + 1, qe - q - 1);
            id = id.substr(0, id.find('='));
            r.ids.push_back(id);
            q = qe;
        }
        rows.push_back(r);
    }
    auto names = [](const std::string& pat, const char* id) {
        return pat.back() == '*' ? std::strncmp(id, pat.c_str(), pat.size() - 1) == 0 : pat == id;
    };
    std::unique_ptr<SoundData> d(new SoundData);
    char err[256];
    CHECK(readText("oscairn-sampler-sound/0\nsample s\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
    for (int part = 0; part < 2; ++part) {
        const int count = part ? int(kPartParamCount) : int(kParamCount);
        for (int i = 0; i < count; ++i) {
            const ParamDef& def = part ? kPartParamDefs[i] : kParamDefs[i];
            char status = 0;
            for (const Row& r : rows)
                if ((r.table == "Part") == bool(part))
                    for (const std::string& id : r.ids)
                        if (names(id, def.id)) status = status == 0 || status == r.status ? r.status : 'p';
            if (!status) { ++failures; std::printf("  docs/coverage.md names no row for `%s`\n", def.id); continue; }
            if (status == 'p') continue;
            for (int v = def.lo; v <= def.hi; ++v) {
                if (v == def.def) continue;
                bool reported = false;
                for (int type : {18, 0, 4}) {
                    std::unique_ptr<SoundData> x(new SoundData(*d));
                    x->element[0].v[FilType] = int16_t(type);
                    if (part) x->part[i] = int16_t(v); else x->element[0].v[i] = int16_t(v);
                    reported |= notCovered(*x, nullptr, 0) > 0;
                }
                if (reported != (status == 'n')) {
                    ++failures;
                    std::printf("  docs/coverage.md says %s for `%s`, notCovered() %s value %d\n", status == 'y' ? "yes" : "no", def.id,
                                reported ? "reports" : "accepts", v);
                    break;
                }
            }
        }
    }
}

// ---- laws (the fork's documented values) ----
static void lawValues() {
    CHECK(laws::boxSource(80) == 642.0f && laws::boxSource(96) == 772.0f && laws::boxSource(127) == 1024.0f && laws::boxSource(64) == 512.0f);
    NEAR(20 * std::log10(laws::filterGain(230)), -5.45, 1e-4);   // K21: the default gain
    NEAR(laws::levelGain(127), 1.0, 1e-7);
    NEAR(20 * std::log10(laws::levelGain(64)), -0.375 * std::round(40 * std::log10(127.0 / 64) / 0.375), 1e-5);
    NEAR(laws::attackSeconds(30), 0.00435516, 1e-7);
    NEAR(laws::releaseSecondsPer60dB(127), 105.719, 1e-3);  // the fork 0.8.4: equal to 126, as measured
    NEAR(laws::filterDamping(16), 1.0, 1e-6);
    NEAR(laws::dampingLimit(440.0 * std::exp2(4812.0 / 1200)), 1.0016, 1e-3);
    NEAR(laws::cutoffCents(244), -2909.5, 0.5);  // between the measured knots 240 and 256
    NEAR(laws::cutoffCents(8), -5772.0, 0.5);     // the bottom of the range, measured (no extrapolation)
    NEAR(laws::cutoffCents(300), -2416.0, 0.5);   // the fork's knots from 264 on (K20)
    NEAR(laws::filterReleaseFactor(86), 0.9525, 1e-6);  // the filter envelope's release, measured
    NEAR(laws::filterReleaseFactor(88), 1.0, 1e-6);
    NEAR(laws::filterReleaseFactor(92), 0.973, 1e-6);
    const laws::Velocity flat;
    NEAR(laws::velocityGain(flat, 1), 1.0, 1e-7);  // sensitivity 0: every velocity at full level
    NEAR(laws::filterDepthVelocityFactor(39, 2, 100), 1.0 + 39.0 / 64 * (0.854 + 0.131 * 4.0 / 16 - 1.0), 1e-6);
}

// ---- voices ----
// A stand-in for the shell's I/O thread over one region's whole audio (a stream's source): hands every
// active stream its next frames (at most `late` a call when non-zero), loop and zero tail as the shell's.
struct StreamFill {
    const int16_t* data = nullptr;  // the region's frames from 0
    int64_t frames = 0;
    uint32_t head = 0;
    uint8_t channels = 1;
    int64_t late = 0;
    const SampleView* view = nullptr;
    void serve(Core& core) const {
        for (uint32_t k = 0; k < kStreams; ++k) {
            Stream& st = core.streams()[k];
            const uint8_t state = st.state.load(std::memory_order_acquire);
            if (state == Stream::Released) { st.written = 0; st.consumed = 0; st.state.store(Stream::Free, std::memory_order_release); continue; }
            if (state != Stream::Active || st.source != this) continue;
            int64_t w = st.written.load(), n = 0;
            const int64_t c = st.consumed.load(std::memory_order_acquire);
            const int64_t total = frames + kGuardPost - head;
            for (; w < total && w - c < kStreamFrames && (!late || n < late); ++w, ++n) {
                const int64_t r = head + w;
                for (int ch = 0; ch < channels; ++ch) st.ring[(w % kStreamFrames) * channels + ch] = r < frames ? data[r * channels + ch] : 0;
            }
            st.written.store(w, std::memory_order_release);
        }
    }
};
struct Rig {
    std::vector<int16_t> pcm;
    std::unique_ptr<SoundData> data{new SoundData};
    std::unique_ptr<Compiled> sound{new Compiled};
    std::unique_ptr<Core> core{new Core};
    SampleView view;
    // a sound over every key on a generated sample (interleaved frames at `rate`), root 60
    Rig(const std::string& element, const std::vector<int16_t>& frames, int channels, float rate, const char* loop, double sr = 48000, const std::string& region = "") {
        pcm.assign(size_t((kGuardPre + kGuardPost) * channels), 0);
        pcm.insert(pcm.begin() + kGuardPre * channels, frames.begin(), frames.end());
        view = {pcm.data() + kGuardPre * channels, uint32_t(frames.size() / size_t(channels)), uint8_t(channels), rate};
        const std::string text = "oscairn-sampler-sound/0\nsample s\nelement " + element + "\nregion key=0-127 root=60 element=0 sample=0 " + region + (loop ? std::string(" loop=") + loop : "") + "\n";
        char err[256];
        if (!readText(text.c_str(), *data, err, sizeof err)) { std::printf("  sound: %s\n", err); ++failures; }
        const std::vector<SampleView> views(data->regions, view);
        if (!compile(*data, views.data(), *sound, err, sizeof err)) { std::printf("  compile: %s\n", err); ++failures; }
        core->prepare(sr);
        core->install(0, sound.get());
        core->setGain(0, 1, 0);
    }
    // a whole sound text over the one generated mono sample
    Rig(const char* text, const std::vector<int16_t>& frames, float rate, double sr) {
        pcm.assign(size_t(kGuardPre + kGuardPost), 0);
        pcm.insert(pcm.begin() + kGuardPre, frames.begin(), frames.end());
        view = {pcm.data() + kGuardPre, uint32_t(frames.size()), 1, rate};
        char err[256];
        if (!readText(text, *data, err, sizeof err)) { std::printf("  sound: %s\n", err); ++failures; }
        const std::vector<SampleView> views(data->regions, view);
        if (!compile(*data, views.data(), *sound, err, sizeof err)) { std::printf("  compile: %s\n", err); ++failures; }
        core->prepare(sr);
        core->install(0, sound.get());
    }
    // The region's frames from `head` on stream instead (the data past head made unusable, so a read of it
    // shows); `late` frames are handed over at most each block (0: every frame at once), the stand-in I/O thread.
    StreamFill fill;
    std::vector<int16_t> headOnly;
    void stream(uint32_t head, int64_t late = 0) {
        const int c = view.channels;
        fill = {view.data, int64_t(view.frames), head, uint8_t(c), late};
        headOnly.assign(pcm.begin(), pcm.end());
        for (size_t i = (kGuardPre + head) * size_t(c); i < headOnly.size(); ++i) headOnly[i] = 12345;
        SampleView v = view;
        v.data = headOnly.data() + kGuardPre * c; v.head = head; v.stream = &fill;
        const std::vector<SampleView> views(data->regions, v);
        char err[256];
        if (!compile(*data, views.data(), *sound, err, sizeof err)) { std::printf("  compile: %s\n", err); ++failures; }
        core->install(0, sound.get());
    }
    // renders n frames in blocks of `block`, each split at the given frame offsets
    std::vector<float> run(long n, int block = 128, std::vector<int> splits = {}) {
        std::vector<float> out;
        std::vector<float> L(static_cast<size_t>(block)), R(static_cast<size_t>(block));
        for (long done = 0; done < n; done += block) {
            if (fill.data) fill.serve(*core);
            std::fill(L.begin(), L.end(), 0.f); std::fill(R.begin(), R.end(), 0.f);
            int at = 0;
            for (int s : splits) if (s > at && s < block) { core->render(L.data() + at, R.data() + at, uint32_t(s - at), uint32_t(at)); at = s; }
            core->render(L.data() + at, R.data() + at, uint32_t(block - at), uint32_t(at));
            for (int i = 0; i < block; ++i) { out.push_back(L[size_t(i)]); out.push_back(R[size_t(i)]); }
        }
        return out;
    }
};

static std::vector<int16_t> constant(int n, int16_t v) { return std::vector<int16_t>(size_t(n), v); }
// full-scale level of a gain-1 voice at centre pan, per channel: the reference's staging (-9.43 dB)
static const double kUnit = std::pow(10.0, -9.43 / 20) / 32768;

// The attack: a straight line in amplitude from the initial level, reaching the attack level after
// attackSeconds(index) x attackDurationFactor seconds; the first sounding frame already one step up.
static void attackShape() {
    Rig r("ampeg_attack=60 ampeg_decay1=127 ampeg_decay2=127", constant(48000, 16384), 1, 48000.f, "100-40000");
    r.core->setInterp(Interp::Hermite);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto out = r.run(9600);
    const double unit = 16384 * kUnit;
    const double samples = laws::attackSeconds(60) * laws::attackDurationFactor(0, 127) * 48000.0;
    double worst = 0;
    for (int i = 0; i < 9600; ++i) {
        const double want = std::min(1.0, (i + 1) / samples) * unit;
        worst = std::max(worst, std::fabs(out[size_t(2 * i)] - want));
    }
    NEAR(worst, 0.0, 2e-6);
    NEAR(out[2 * 9000], unit, 1e-6);
}

// The envelope level (dB) at which a released voice of output gain `gain` (with its source at full scale, at full
// envelope) ends: its output at -96 dBFS, or the release's own end, -96.45 dB, whichever comes first.
static double quietDb(double gain) { return std::max(-96.45, -96.0 - 20 * std::log10(gain)); }

// A release: a straight line in dB at the table's time per 60 dB, falling to -96.45 dB below full
// scale (the reference's end, measured), whatever its start; the voice ends there, or once its output is below
// -96 dBFS (here the staging's 9.43 dB down: at -86.57 dB).
static void releaseShape() {
    Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=64", constant(48000, 16384), 1, 48000.f, "100-40000");
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    auto out = r.run(1280);
    r.core->noteOff(0);
    auto rel = r.run(96000);
    const double perSample = -60.0 / (laws::releaseSecondsPer60dB(64) * 48000.0);
    const double g0 = out[2 * 1279];
    for (int i : {0, 100, 1000, 10000, 20000, 30000}) NEAR(20 * std::log10(rel[size_t(2 * i)] / g0), perSample * (i + 1), 2e-3);
    const double endDb = quietDb(kUnit * 32768);
    const int end = int(endDb / perSample);  // the frame the release reaches it
    NEAR(20 * std::log10(rel[size_t(2 * (end - 200))] / g0), endDb + 200 * -perSample, 0.05);  // still sounding
    CHECK(rel[size_t(2 * (end + 32))] == 0.0f);  // ended within two control steps
    CHECK(!r.core->voice(0).sounding);
}

// The quiet end: a released voice ends when its output gain is below -96 dBFS, its level boxes at their top. A long
// release (index 127) of a quiet element ends at the frame the release law and its gains predict, long before its
// envelope's full span; the bound holds with the box on the element level moved to its top just before; a held note
// at a quieter sustain and a note the pedal holds (a half damper element releasing under it) do not end by it.
static void quietEnd() {
    const double per60 = laws::releaseSecondsPer60dB(127), perSample = -60.0 / (per60 * 48000.0);
    const std::string element = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127 amp_level=40";
    const std::string text = "oscairn-sampler-sound/0\npart box1_src=1 box1_dst=60 box1_ratio=63\nsample s\nelement " + element +
                             "\nregion key=0-127 root=60 element=0 sample=0 loop=100-40000\n";
    // the element at level 40, the box able to take it to 127: the bound is the top's (the source at full scale)
    const double endDb = quietDb(kUnit * 32768 * laws::levelGain(127));
    const long end = long(endDb / perSample), full = long(-96.45 / perSample);
    CHECK(end < full * 9 / 10);
    for (bool wheel : {false, true}) {
        Rig r(text.c_str(), constant(48000, 16384), 48000.f, 48000);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(1280);
        r.core->noteOff(0);
        const long upAt = (end - 4800) / 128 * 128;
        r.run(upAt);
        if (wheel) r.core->setModWheel(0, 1.0f);  // the element level to its top
        const auto tail = r.run(9600);
        long last = -1;
        double loud = 0;
        for (long i = 0; i < 9600; ++i) {
            const double x = std::fabs(tail[size_t(2 * i)]);
            if (x > 0) last = upAt + i;
            if (upAt + i > end - 2400) loud = std::max(loud, x * 2);  // the source is at half scale
        }
        NEAR(double(last), double(end), 40.0);
        CHECK(!r.core->voice(0).sounding);
        if (wheel) CHECK(loud < std::pow(10.0, -96.0 / 20) * 1.01);  // at its top it was still below -96 dBFS before the end
    }
    // held at a sustain below -96 dBFS: plays on
    {
        Rig r("ampeg_attack=0 ampeg_decay1=0 ampeg_decay1_level=8 ampeg_decay2=0 ampeg_decay2_level=8 amp_level=8", constant(48000, 16384), 1, 48000.f, "100-40000");
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(96000);
        CHECK(r.core->voice(0).sounding);
    }
    // the key up under the pedal: a half damper element releases, and plays on past the quiet end
    {
        Rig r(("half_damper=1 half_damper_time=127 " + element).c_str(), constant(48000, 16384), 1, 48000.f, "100-40000");
        r.core->setSustain(0, 1.0f);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(1280);
        r.core->keyUp(0);
        r.run(end + 9600);
        CHECK(r.core->voice(0).sounding);
    }
}

// A note starts on its exact frame, wherever the render calls are split; splitting a block does not
// change the sound (control steps stay on the block's grid).
static void startsAndSplits() {
    std::vector<int16_t> noise(40000);
    uint32_t s = 1;
    for (auto& x : noise) { s = s * 1664525u + 1013904223u; x = int16_t(int32_t(s) >> 18); }
    const std::string el = "ampeg_attack=0 fil_type=0 fil_cutoff=600 fileg_depth=30 fileg_decay1=40";
    Rig a(el, noise, 1, 44100.f, "1000-39000"), b(el, noise, 1, 44100.f, "1000-39000");
    std::vector<float> la(128), ra(128), lb(128), rb(128);
    a.core->render(la.data(), ra.data(), 37, 0);
    a.core->noteOn(3, 0, 0, 64, 0.7f);
    a.core->render(la.data() + 37, ra.data() + 37, 91, 37);
    b.core->render(lb.data(), rb.data(), 20, 0);
    b.core->render(lb.data() + 20, rb.data() + 20, 17, 20);
    b.core->noteOn(3, 0, 0, 64, 0.7f);
    b.core->render(lb.data() + 37, rb.data() + 37, 50, 37);
    b.core->render(lb.data() + 87, rb.data() + 87, 41, 87);
    int first = -1;
    for (int i = 0; i < 128; ++i) if (first < 0 && la[size_t(i)] != 0.f) first = i;
    CHECK(first == 37);
    CHECK(la == lb && ra == rb);
    const auto x = a.run(48000), y = b.run(48000, 128, {5, 16, 33, 100});
    CHECK(x == y);
}

// Looped playback: at the root, at the sample's own rate, with Hermite, every output frame is a sample
// frame (integer positions), across loop ends; a loop shorter than a step is stitched several times.
static void loops() {
    std::vector<int16_t> ramp(200);
    for (int i = 0; i < 200; ++i) ramp[size_t(i)] = int16_t(i * 100);
    Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127", ramp, 1, 48000.f, "150-157");
    r.core->setInterp(Interp::Hermite);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto out = r.run(512);
    int bad = 0;
    for (int i = 0; i < 512; ++i) {
        const int frame = i < 157 ? i : 150 + (i - 150) % 7;
        if (std::fabs(out[size_t(2 * i)] - frame * 100 * kUnit) > 1e-6) ++bad;
    }
    CHECK(bad == 0);
}

// Pan: the key bank's pan and the element's add in raw steps (-100..100 as 1..127), then the balance
// law: the near side keeps the centre level, the far side falls as sin^2 on the 0.375 dB grid.
static void panLaws() {
    struct { const char* region; int elementPan; double left, right; } cases[] = {
        {"pan=-100", 64, 1.0, 0.0},    // a hard-left key bank: centre level on the left, nothing right
        {"pan=-100", 1, 1.0, 0.0},     // pushed further left: clamped
        {"pan=100", 1, 1.0, 1.0},      // hard right plus hard left: centre, both sides at the centre level
        {"pan=100", 32, std::pow(10.0, -6.0 / 20), 1.0},  // raw 95: the left side sin^2(pi/4), on the grid
        {"", 96, std::pow(10.0, -6.375 / 20), 1.0},  // raw 96, 31 steps from the edge: 17 grid steps
    };
    for (auto& c : cases) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan=" + std::to_string(c.elementPan), constant(30000, 16384), 1, 44100.f, "100-29000", 44100, c.region);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto out = r.run(4800);
        NEAR(out[2 * 4000], 16384 * kUnit * c.left, 1e-7);
        NEAR(out[2 * 4000 + 1], 16384 * kUnit * c.right, 1e-7);
    }
}

// Filter types 4 and 5: a low-pass (a resonant section, or a one-pole) and a fixed high-pass section
// with damping 1 at the HPF cutoff (the fork's ElementFilter, K23; checked against the reference in
// docs/acceptance.md (d)). DC is blocked; a tone far above the high-pass and below the low-pass passes
// at the filter gain.
static std::vector<int16_t> sine(int n, double hz, double rate, double amp) {
    std::vector<int16_t> s(size_t(n), 0);
    for (int i = 0; i < n; ++i) s[size_t(i)] = int16_t(std::lround(amp * std::sin(2 * 3.14159265358979 * hz * i / rate)));
    return s;
}
static double rmsOf(const std::vector<float>& out, int from, int to) {
    double a = 0;
    for (int i = from; i < to; ++i) a += double(out[size_t(2 * i)]) * out[size_t(2 * i)];
    return std::sqrt(a / (to - from));
}
static void filterTypes45() {
    const double gain = std::pow(10.0, -5.45 / 20);  // filter gain 230
    for (const char* type : {"fil_type=4", "fil_type=5"}) {
        const std::string el = std::string("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_cutoff=1023 ") + type;
        Rig dc(el, constant(44100, 16384), 1, 44100.f, "100-44000", 44100);
        dc.core->setInterp(Interp::Hermite);
        dc.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = dc.run(44100);
        CHECK(std::fabs(o[2 * 44000]) < 1e-3 * 16384 * kUnit);  // the high-pass section removes DC
        // 1 kHz (an integer number of cycles in the loop) passes at the filter gain
        Rig tone(el, sine(44100, 1000, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        tone.core->setInterp(Interp::Hermite);
        tone.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto x = tone.run(22050);
        NEAR(20 * std::log10(rmsOf(x, 11025, 22050) / (16384 * kUnit * gain / std::sqrt(2.0))), 0.0, 0.3);
    }
    // element EQ Boost12 with a filter: +12.04 dB; with the filter Thru: bypassed
    for (const char* f : {"fil_type=4 fil_cutoff=1023", "fil_type=18"}) {
        double lv[2];
        for (int b = 0; b < 2; ++b) {
            Rig x(std::string("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ") + f + (b ? " eq_type=3" : ""), sine(44100, 1000, 44100, 16384), 1, 44100.f, "0-44100", 44100);
            x.core->setInterp(Interp::Hermite);
            x.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = x.run(22050);
            lv[b] = 20 * std::log10(rmsOf(o, 11025, 22050));
        }
        NEAR(lv[1] - lv[0], f[9] == '4' ? 20 * std::log10(4.0) : 0.0, 1e-3);
    }
    // the high-pass at HPF cutoff 512 (about 440 Hz): 110 Hz falls about 24 dB (two octaves at 12 dB)
    Rig lo("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=4 fil_cutoff=1023 fil_hpf_cutoff=512", sine(44100, 110, 44100, 16384), 1, 44100.f, "0-44100", 44100);
    lo.core->setInterp(Interp::Hermite);
    lo.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto y = lo.run(22050);
    const double down = 20 * std::log10(rmsOf(y, 11025, 22050) / (16384 * kUnit * gain / std::sqrt(2.0)));
    CHECK(down < -18 && down > -30);
    // the high-pass key follow (measured: the cutoff's law about key 60): at key 84 (the sample's root there too, so the
    // tone stays 110 Hz) key follow 0 moves the high-pass 4800 cents down: the tone passes; at 64 it does not move
    for (int kf : {0, 64}) {
        const std::string text = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=4 fil_cutoff=1023 fil_hpf_cutoff=512 fil_hpf_keyfollow="
                                 + std::to_string(kf) + "\nregion key=0-127 root=84 element=0 sample=0 loop=0-44100\n";
        Rig k(text.c_str(), sine(44100, 110, 44100, 16384), 44100.f, 44100);
        k.core->setGain(0, 1, 0);
        k.core->setInterp(Interp::Hermite);
        k.core->noteOn(0, 0, 0, 84, 1.0f);
        const auto z = k.run(22050);
        const double at = 20 * std::log10(rmsOf(z, 11025, 22050) / (16384 * kUnit * gain / std::sqrt(2.0)));
        if (kf == 0) NEAR(at, 0.0, 1.0); else CHECK(at < -18 && at > -30);
    }
}

// The element EQ against the reference's response (white noise through type 0 wide open, each take fitted
// within 0.04 dB rms; the targets are those fits at the given frequencies): a sine through the EQ against
// the same with the EQ thru, at 44.1 kHz.
// Types 1, 2, 3, 6, 7 and 10 (docs/acceptance.md (t)): a sine's level through each against the sections' own response at
// 44.1 kHz (the unit-delay state-variable section and one-pole of the fork's design), computed here independently
static double sectionDb(double f, double h, double d, int kind) {  // kind 0 low-pass, 1 high-pass, 2 one-pole low-pass, 3 band-pass
    h = std::min(h, laws::kTopHz);
    const double w = 2 * 3.14159265358979 * f / 44100, cr = std::cos(w), ci = -std::sin(w), c2r = std::cos(2 * w), c2i = -std::sin(2 * w);
    auto mag = [](double ar, double ai) { return std::sqrt(ar * ar + ai * ai); };
    if (kind == 2) {
        const double F = std::min(1.0, 2 * std::sin(3.14159265358979 * h / 44100));
        return 20 * std::log10(F / mag(1 - (1 - F) * cr, -(1 - F) * ci));
    }
    const double F = 2 * std::sin(3.14159265358979 * h / 44100);
    d = std::min(d, double(laws::dampingLimit(h)));
    if (kind == 3) {  // the state-variable band tap (the fork's design at unit delay): matches the engine's bandSection
        // band = kf high + k band1 with the fork's coefficients at g = 0: k = 1, kf = F, kfg = 0, inv = 1,
        // ci = F + d, ki = 1; high = x - (F + d) band1 - low1, low = F band1 + low1. The band transfer
        // band / x = F (1 - z^-1) / D, D = 1 - (2 - F^2 - F d) z^-1 + (1 - F d) z^-2 (the standard SVF band)
        const double b1 = 2 - F * F - F * d, b2 = 1 - F * d;
        const double den = mag(1 - b1 * cr + b2 * c2r, -b1 * ci + b2 * c2i);
        const double num = F * mag(1 - cr, -ci);
        return 20 * std::log10(num / den);
    }
    const double a1 = 2 - F * F - F * d, a2 = 1 - F * d;
    const double den = mag(1 - a1 * cr + a2 * c2r, -a1 * ci + a2 * c2i);
    const double num = kind == 0 ? F * F : mag(1 - 2 * cr + c2r, -2 * ci + c2i);
    return 20 * std::log10(num / den);
}
static void filterTypes() {
    struct Point { int type, cutoff, res, hz; };
    const Point points[] = {{1, 384, 64, 201}, {1, 384, 64, 1000}, {2, 512, 32, 446}, {2, 512, 32, 2000}, {3, 384, 48, 1976}, {3, 384, 48, 300},
                            {6, 512, 16, 110}, {6, 512, 16, 1000}, {7, 512, 0, 110}, {10, 512, 64, 446}, {10, 512, 64, 110}, {10, 512, 64, 4000},
                            // types 8 and 16 (fitted to data/measurements/filter-types-2026-12-05b): a sine at each measured
                            // cutoff's frequency (the band's peak), against the two band sections' own response
                            {8, 128, 0, 37}, {8, 256, 0, 89}, {8, 384, 0, 201}, {8, 512, 0, 446}, {8, 640, 0, 1175}, {8, 768, 0, 2816},
                            {8, 512, 32, 446}, {8, 512, 64, 446}, {8, 512, 96, 446}, {16, 128, 0, 37}, {16, 256, 0, 89}, {16, 384, 0, 201},
                            {16, 512, 0, 446}, {16, 640, 0, 1175}, {16, 768, 0, 2816}, {16, 512, 32, 446}, {16, 512, 64, 446}, {16, 512, 96, 446}};
    for (const Point& q : points) {
        const double h = laws::filterCutoffHz(q.cutoff, 0), d = laws::filterDamping(q.res);
        double want = 0;
        switch (q.type) {
        case 1: want = sectionDb(q.hz, h, d, 0) + sectionDb(q.hz, h, 1, 0); break;
        case 2: want = sectionDb(q.hz, h, d, 0) + sectionDb(q.hz, h, 0, 2); break;
        case 3: want = sectionDb(q.hz, laws::filterCutoffHz(q.cutoff + 340, 0), d, 0) + sectionDb(q.hz, h, 0, 2); break;  // 340 indices higher
        case 6: want = 2 * sectionDb(q.hz, h, d, 1); break;
        case 7: want = sectionDb(q.hz, h, d, 1); break;
        case 10: { const double s = std::exp2(38.2 * (q.res - 7.5) / 1200); want = sectionDb(q.hz, h * s, 1, 0) + sectionDb(q.hz, h / s, 1, 1); } break;
        case 8: want = 2 * sectionDb(q.hz, h, d, 3); break;  // two band sections in series
        case 16: want = sectionDb(q.hz, h, d, 3) + 6.02; break;  // the same twice the amplitude (+6 dB)
        }
        const std::string el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type=" + std::to_string(q.type) + " fil_cutoff="
                             + std::to_string(q.cutoff) + " fil_resonance=" + std::to_string(q.res);
        Rig tone(el, sine(44100, q.hz, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        tone.core->setInterp(Interp::Hermite);
        tone.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto x = tone.run(44100);
        const double got = 20 * std::log10(rmsOf(x, 22050, 44100) / (16384 * kUnit * laws::filterGain(230) / std::sqrt(2.0)));
        if (std::fabs(got - want) > 0.3) { ++failures; std::printf("  type %d cutoff %d resonance %d at %d Hz: %.2f dB, want %.2f\n", q.type, q.cutoff, q.res, q.hz, got, want); }
    }
    // types 8 and 16 against the reference's takes (data/measurements/filter-types-2026-12-05b, scripts/an.py: the take's
    // 1/6-octave band minus its session's thru; docs/acceptance.md (t2)): the band with the take's peak and the bands an
    // octave either side, against a sine at the band's centre through the type over the same through the thru (type 18)
    struct Take { int type, cutoff, res, level; double hz, db; };
    const Take takes[] = {{8, 512, 0, 127, 236, -21.23}, {8, 512, 0, 127, 472, -17.67}, {8, 512, 0, 127, 944, -21.47},
                          {8, 640, 0, 127, 667, -20.79}, {8, 640, 0, 127, 1335, -17.63}, {8, 640, 0, 127, 2670, -21.12},
                          {8, 768, 0, 127, 2119, -18.97}, {8, 768, 0, 127, 4238, -17.01}, {8, 768, 0, 127, 8476, -18.84},
                          {8, 512, 32, 40, 236, -12.18}, {8, 512, 32, 40, 472, 5.94}, {8, 512, 32, 40, 944, -14.34},
                          {16, 512, 0, 127, 236, -7.44}, {16, 512, 0, 127, 472, -5.63}, {16, 512, 0, 127, 944, -7.54},
                          {16, 640, 0, 127, 667, -7.20}, {16, 640, 0, 127, 1335, -5.61}, {16, 640, 0, 127, 2670, -7.36},
                          {16, 768, 0, 127, 2119, -6.29}, {16, 768, 0, 127, 4238, -5.31}, {16, 768, 0, 127, 8476, -6.22},
                          {16, 512, 32, 40, 236, -2.94}, {16, 512, 32, 40, 472, 6.18}, {16, 512, 32, 40, 944, -4.00}};
    auto toneLevel = [](const std::string& el, double hz) {
        Rig tone("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 " + el, sine(44100, hz, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        tone.core->setInterp(Interp::Hermite);
        tone.core->noteOn(0, 0, 0, 60, 1.0f);
        return rmsOf(tone.run(44100), 22050, 44100);
    };
    for (const Take& q : takes) {
        const std::string lv = " amp_level=" + std::to_string(q.level);
        const double got = 20 * std::log10(toneLevel("fil_type=" + std::to_string(q.type) + " fil_cutoff=" + std::to_string(q.cutoff) + " fil_resonance="
                                                     + std::to_string(q.res) + lv, q.hz) / toneLevel("fil_type=18" + lv, q.hz));
        if (std::fabs(got - q.db) > 0.75) { ++failures; std::printf("  type %d cutoff %d resonance %d at %.0f Hz: %.2f dB, the reference %.2f\n", q.type, q.cutoff, q.res, q.hz, got, q.db); }
    }
    // every built type at the extremes of cutoff and resonance (width) stays finite and within the sections' own peak gain
    for (int type : {0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 16})
        for (int cutoff : {0, 300, 512, 900, 1023})
            for (int res : {0, 127}) {
                const std::string el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type=" + std::to_string(type) + " fil_cutoff="
                                     + std::to_string(cutoff) + " fil_resonance=" + std::to_string(res) + " fil_hpf_cutoff=" + std::to_string(cutoff / 2);
                Rig r(el, sine(44100, 7000, 44100, 16384), 1, 44100.f, "0-44100", 44100);
                for (int k = 0; k < 6; ++k) r.core->noteOn(uint32_t(k), 0, 0, 12 + 20 * k, 1.0f);  // the tone at six pitches
                const auto x = r.run(44100);
                float peak = 0;
                bool finite = true;
                for (float v : x) { finite &= std::isfinite(v); peak = std::max(peak, std::fabs(v)); }
                if (!finite || peak > 6 * 16384 * kUnit * 2.0e4f) { ++failures; std::printf("  type %d cutoff %d resonance %d: peak %g\n", type, cutoff, res, double(peak)); }
            }
    // the new band types at 96 kHz (the sample-rate path of the shared section) stay finite and bounded at the
    // extremes; the level model above is the 44.1 kHz reference rate, so this checks stability, not level
    for (int type : {8, 16})
        for (int cutoff : {0, 512, 1023})
            for (int res : {0, 64, 127}) {
                const std::string el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type=" + std::to_string(type) + " fil_cutoff="
                                     + std::to_string(cutoff) + " fil_resonance=" + std::to_string(res);
                Rig r(el, sine(96000, 7000, 96000, 16384), 1, 96000.f, "0-96000", 96000);
                r.core->noteOn(0, 0, 0, 60, 1.0f);
                const auto x = r.run(96000);
                float peak = 0;
                bool finite = true;
                for (float v : x) { finite &= std::isfinite(v); peak = std::max(peak, std::fabs(v)); }
                if (!finite || peak > 6 * 16384 * kUnit * 2.0e4f) { ++failures; std::printf("  96k type %d cutoff %d resonance %d: peak %g\n", type, cutoff, res, double(peak)); }
            }
}

static void elementEq() {
    struct Case { const char* eq; double hz, db; } cases[] = {
        {"eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 1000, 11.96}, {"eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 250, 1.74},
        {"eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 4000, 1.98}, {"eq_type=1 eq_freq1=157 eq_gain1=48 eq_q=8", 500, -1.74},
        {"eq_type=1 eq_freq1=157 eq_gain1=48 eq_q=8", 1000, -5.95}, {"eq_type=1 eq_freq1=220 eq_gain1=96 eq_q=8", 4000, 7.84},
        {"eq_type=1 eq_freq1=220 eq_gain1=96 eq_q=8", 12000, 6.91}, {"eq_type=0 eq_freq1=80 eq_gain1=96", 250, 9.33},
        {"eq_type=0 eq_freq1=80 eq_gain1=96", 1000, 2.79}, {"eq_type=0 eq_freq2=200 eq_gain2=32", 2000, -3.62},
        {"eq_type=0 eq_freq2=200 eq_gain2=32", 8000, -10.31}, {"eq_type=0 eq_freq1=80 eq_gain1=96 eq_freq2=200 eq_gain2=32", 2000, 0.91 - 3.62},
        {"eq_type=1 eq_freq1=243 eq_gain1=96 eq_q=8", 8665, 10.36},  // past the top threshold: the Q's own frequency
        {"eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=31", 1000, 11.25},
    };
    for (const Case& c : cases) {
        double lv[2];
        for (int b = 0; b < 2; ++b) {
            Rig x(std::string("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=1023 fileg_depth=0 ") + (b ? c.eq : "eq_type=5"),
                  sine(44100, c.hz, 44100, 8192), 1, 44100.f, "0-44100", 44100);
            x.core->setInterp(Interp::Hermite);
            x.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = x.run(22050);
            lv[b] = 20 * std::log10(rmsOf(o, 11025, 22050));
        }
        if (std::fabs(lv[1] - lv[0] - c.db) > 0.1) { ++failures; std::printf("  %s at %g Hz: %+.2f dB, the reference %+.2f\n", c.eq, c.hz, lv[1] - lv[0], c.db); }
    }
}

// Interpolation: at the root (a 44.1 kHz source at 44.1 kHz) the kernel passes the source unchanged, as
// the reference does; above the root its cutoff follows the step, below it stays 1.0 (both measured:
// laws::kernelCutoff). The bank in core/kernels.cpp is kernelTap()'s (`pcbench kernels`), rows summing to 1.
static void kernelByTransposition() {
    NEAR(laws::kernelCutoff(1.0), 1.0, 1e-6);
    NEAR(laws::kernelCutoff(0.97), 1.0, 1e-6);
    NEAR(laws::kernelCutoff(0.5), 1.0, 1e-6);
    NEAR(laws::kernelCutoff(1.498), 0.33, 1e-6);
    NEAR(laws::kernelCutoff(1.944), 0.065, 1e-6);
    NEAR(laws::kernelCutoff(4.0), 0.05, 1e-6);
    double worstTap = 0, worstSum = 0;
    for (int k = 0; k < kKernelBank; ++k)
        for (int ph = 0; ph <= kPhases; ++ph) {
            double sum = 0;
            for (int i = 0; i < kTaps; ++i) {
                const float t = kSinc[k * kKernelFloats + ph * kTaps + i];
                worstTap = std::max(worstTap, std::fabs(t - kernelTap(k, ph, i)));
                sum += t;
            }
            worstSum = std::max(worstSum, std::fabs(sum - 1));
        }
    NEAR(worstTap, 0.0, 1e-7);
    NEAR(worstSum, 0.0, 1e-6);
    for (int i = 0; i < kTaps; ++i) CHECK(kSinc[i] == (i == kTaps / 2 - 1 ? 1.0f : 0.0f));
    std::vector<int16_t> noise(30000);
    uint32_t s = 7;
    for (auto& x : noise) { s = s * 1664525u + 1013904223u; x = int16_t(int32_t(s) >> 17); }
    Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127", noise, 1, 44100.f, "100-29000", 44100);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto out = r.run(4096);
    double worst = 0;
    for (int i = 64; i < 4096; ++i) worst = std::max(worst, std::fabs(out[size_t(2 * i)] - noise[size_t(i)] * kUnit));
    NEAR(worst, 0.0, 1e-7);
}

// Key-off elements (element trigger mode 2) start when the note ends, at the note's key and velocity, and
// release 2.0 s after they start (the fork's K42).
static void keyOffElements() {
    Rig r("oscairn-sampler-sound/0\nsample s\n"
          "element ampeg_attack=0 ampeg_release=0\n"
          "element ampeg_attack=0 ampeg_release=40 xa_control=2\n"
          "region key=0-127 root=60 element=0 sample=0 loop=100-29000\n"
          "region key=0-127 root=60 element=1 sample=0 loop=100-29000\n", constant(30000, 16384), 44100.f, 44100);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    r.run(4410);
    CHECK(r.core->elementVoices() == 1);  // the key-off element waits for the release
    r.core->noteOff(0);
    auto a = r.run(44100 * 2 - 640);      // to just before 2.0 s after the key-off element's start
    CHECK(r.core->elementVoices() == 1);  // the first element has gone, the key-off one sounds
    NEAR(a[a.size() - 2], 16384 * kUnit, 1e-6);  // still at its level
    auto b = r.run(44100);
    CHECK(b[2 * 2000] < 0.5 * 16384 * kUnit);  // released 2.0 s after its start (release 40 is fast)
    CHECK(r.core->voiceCount() == 0);
    // under the sustain pedal the key's release starts nothing: the key-off element sounds when the
    // pedal releases the note (measured: docs/acceptance.md (g))
    r.core->setSustain(0, 1.0f);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    r.run(4410);
    r.core->keyUp(0);
    r.run(4410);
    CHECK(r.core->elementVoices() == 1);
    r.core->setSustain(0, 0.0f);
    r.core->noteOff(0);
    r.run(128);
    CHECK(r.core->elementVoices() == 1 && r.core->voice(0).sounding);  // the first element released (fast), the key-off one sounds
}

// Half damper: under the sustain pedal a released half damper element releases at its half damper
// time; the pedal's value moves the release index between that and its own release index; with the
// pedal up it takes its own (measured: docs/acceptance.md (g)).
static void halfDamper() {
    Rig r("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_release=40 half_damper=1 half_damper_time=103\n"
          "region key=0-127 root=60 element=0 sample=0 loop=100-29000\n", constant(30000, 16384), 44100.f, 44100);
    auto slope = [&](long n) {  // dB/s over n frames
        const auto x = r.run(n);
        return 20 * std::log10(x[x.size() - 2] / x[2 * 128]) / ((n - 129) / 44100.0);
    };
    struct { float pedal; bool up; int index; double tol; } cases[] = {{1.0f, true, 103, 0.05}, {64.0f / 127.0f, true, 72, 0.3}, {0.0f, false, 40, 15.0}};
    for (auto& c : cases) {  // each from the full level
        r.core->setSustain(0, c.pedal);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(4096);
        if (c.up) r.core->keyUp(0); else r.core->noteOff(0);
        NEAR(slope(c.index == 40 ? 512 : 22050), -60.0 / laws::releaseSecondsPer60dB(c.index), c.tol);
        r.core->kill(0);
    }
    // an envelope still in its decays plays on under the pedal; the half damper waits for the sustain
    {
        Rig d("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=100 ampeg_decay1_level=64 ampeg_release=40 half_damper=1 half_damper_time=103\n"
              "region key=0-127 root=60 element=0 sample=0 loop=100-29000\n", constant(30000, 16384), 44100.f, 44100);
        Rig h("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=100 ampeg_decay1_level=64 ampeg_release=40 half_damper=1 half_damper_time=103\n"
              "region key=0-127 root=60 element=0 sample=0 loop=100-29000\n", constant(30000, 16384), 44100.f, 44100);
        for (Rig* x : {&d, &h}) { x->core->setSustain(0, 1.0f); x->core->noteOn(0, 0, 0, 60, 1.0f); x->run(4096); }
        d.core->keyUp(0);  // h: the key stays down
        const auto a = d.run(44100), b = h.run(44100);
        CHECK(a == b);
    }
    // the pedal pressed only after the key went up: the release slows to the half damper time (measured)
    r.core->setSustain(0, 0.0f);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    r.run(4096);
    r.core->noteOff(0);
    r.run(256);
    r.core->setSustain(0, 1.0f);
    NEAR(slope(22050), -60.0 / laws::releaseSecondsPer60dB(103), 0.05);
    r.core->kill(0);
    // the pedal let go: the release goes on at the element's own index
    r.core->setSustain(0, 1.0f);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    r.run(4096);
    r.core->keyUp(0);
    r.run(4410);
    r.core->setSustain(0, 0.0f);
    r.core->noteOff(0);
    r.run(44100);
    CHECK(r.core->voiceCount() == 0);
}

// ---- what milestone 1 never exercised ----
// cents of a sine's period over [from, to) frames (zero crossings), against the rate's period
static double sineCents(const std::vector<float>& o, int from, int to, double hz, double sr) {
    int first = -1, last = -1, n = 0;
    for (int i = from + 1; i < to; ++i)
        if (o[size_t(2 * (i - 1))] < 0 && o[size_t(2 * i)] >= 0) { if (first < 0) first = i; last = i; ++n; }
    if (n < 2) return 0;
    return 1200 * std::log2((sr * (n - 1) / double(last - first)) / hz);
}
// The element LFO in reference mode through the mod wheel: a 4.848 Hz triangle, pitch depth
// elfoPitchDepthCents and amplitude depth elfoAmpDepthDb peak to peak at the box output c x ratio / 8.
static void elementLfo() {
    Rig a("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 elfo_amp_ratio=32", constant(44100, 16384), 1, 44100.f, "100-44000", 44100);
    a.core->setModWheel(0, 1.0f);
    a.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto o = a.run(44100);
    double lo = 1e9, hi = 0;
    for (int i = 4410; i < 44100; ++i) { lo = std::min(lo, double(o[size_t(2 * i)])); hi = std::max(hi, double(o[size_t(2 * i)])); }
    NEAR(20 * std::log10(hi / lo), laws::elfoAmpDepthDb(4096), 0.2);
    Rig p("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 elfo_pitch_ratio=40", sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
    p.core->setModWheel(0, 1.0f);
    p.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto q = p.run(44100);
    double clo = 1e9, chi = -1e9;
    for (int w = 0; w < 40; ++w) { const double c = sineCents(q, 4410 + w * 882, 4410 + w * 882 + 441, 441, 44100); clo = std::min(clo, c); chi = std::max(chi, c); }
    NEAR(chi - clo, laws::elfoPitchDepthCents(5120), 0.15 * laws::elfoPitchDepthCents(5120));  // 10 ms windows sample the triangle's peaks
    // the same law from a knob box on the element LFO's pitch depth (knob 768, ratio +32: o 3072, 35.97 cents), and nothing at a negative ratio
    for (int ratio : {32, -32}) {
        const std::string text = "oscairn-sampler-sound/0\npart knob1=768 box1_src=8 box1_dst=64 box1_ratio=" + std::to_string(ratio) +
                                 "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
        Rig k(text.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        k.core->setGain(0, 1, 0);
        k.core->setControl(0, 8, 768 / 1023.f);  // the shell starts knob 1 at the sound's value
        k.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto z = k.run(44100);
        double lo2 = 1e9, hi2 = -1e9;
        for (int w = 0; w < 40; ++w) { const double c = sineCents(z, 4410 + w * 882, 4410 + w * 882 + 441, 441, 44100); lo2 = std::min(lo2, c); hi2 = std::max(hi2, c); }
        if (ratio > 0) NEAR(hi2 - lo2, 35.97, 0.15 * 35.97); else NEAR(hi2 - lo2, 0.0, 0.05);
    }
}
// Pitch key follow (measured at every raw value): raw 80 is 40 cents a key, 112 is 160, about the centre note.
static void pitchKeyFollow() {
    struct { int kf, center, key; double cents; } cases[] = {{80, 60, 72, 480}, {80, 60, 48, -480}, {112, 72, 60, 1200 - 1920}, {64, 60, 84, 0}, {96, 60, 61, 100}};
    for (auto& c : cases) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_keyfollow=" + std::to_string(c.kf) + " pitch_keyfollow_center=" + std::to_string(c.center),
              sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        r.core->noteOn(0, 0, 0, c.key, 1.0f);
        const double got = sineCents(r.run(22050), 4410, 22050, 441, 44100);
        if (std::fabs(got - c.cents) > 0.6) { ++failures; std::printf("  key follow %d centre %d key %d: %.2f cents, want %.0f\n", c.kf, c.center, c.key, got, c.cents); }
    }
}
// A moving pitch envelope: the hold level's pitch at the start, the attack level's after the attack.
static void movingPitchEnvelope() {
    Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitcheg_depth=32 pitcheg_hold=16 pitcheg_hold_level=160 pitcheg_attack=20",
          sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto o = r.run(44100);
    NEAR(sineCents(o, 50, 1000, 441, 44100), laws::pitchLevelCents(160, 32), 3.0);  // +600 cents held
    NEAR(sineCents(o, 30000, 44000, 441, 44100), 0.0, 1.0);                          // back at the attack level
}
// Level scaling by key and a non-default velocity curve with time shifts reach the voice.
static void levelScalingAndVelocity() {
    const char* el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_scaling_key1=48 amp_scaling_offset2=-20 amp_scaling_offset4=-40 amp_velsens=32 amp_velcurve=0";
    for (int key : {48, 66, 90}) for (int vel : {40, 100}) {
        Rig r(el, constant(30000, 16384), 1, 44100.f, "100-29000", 44100, "root=" + std::to_string(key));
        r.core->noteOn(0, 0, 0, key, vel / 127.0f);
        const auto o = r.run(4410);
        laws::LevelScaling ls; ls.keys[0] = 48; ls.offsets[1] = -20; ls.offsets[3] = -40;
        laws::Velocity v{32, 0, 0};
        NEAR(o[2 * 4000], 16384 * kUnit * laws::levelScalingGain(ls, key) * laws::velocityGain(v, vel), 1e-6);
    }
    // the attack's time velocity shift: sensitivity +32 at velocity 100 moves the index by 25
    Rig a("ampeg_attack=70 ampeg_decay1=127 ampeg_decay2=127 ampeg_veltime=32", constant(44100, 16384), 1, 44100.f, "100-44000", 44100);
    a.core->noteOn(0, 0, 0, 60, 100 / 127.0f);
    const auto o = a.run(44100);
    const laws::TimeShifts sh = laws::timeShifts({4, 32, 0, 24, 64}, 60, 100);
    const double frames = laws::attackSeconds(70 - sh.attack) * laws::attackDurationFactor(0, 127) * 44100.0;
    NEAR(o[size_t(2 * int(frames / 2))] / (16384 * kUnit), 0.5, 0.01);
}
// A release in the middle of a block starts on its frame, whatever the block size.
static void releaseMidBlock() {
    std::vector<float> outs[2];
    for (int b = 0; b < 2; ++b) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=40 fil_type=0 fil_cutoff=700 fileg_depth=20",
              constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const int block = b ? 96 : 128;
        std::vector<float> L(static_cast<size_t>(block)), R(static_cast<size_t>(block));
        for (long done = 0; done < 8192; done += block) {
            std::fill(L.begin(), L.end(), 0.f); std::fill(R.begin(), R.end(), 0.f);
            const long off = 4133 - done;  // the note-off at frame 4133
            if (off > 0 && off < block) {
                r.core->render(L.data(), R.data(), uint32_t(off), 0);
                r.core->noteOff(0);
                r.core->render(L.data() + off, R.data() + off, uint32_t(block - off), uint32_t(off));
            } else r.core->render(L.data(), R.data(), uint32_t(block), 0);
            for (int i = 0; i < block; ++i) outs[b].push_back(L[size_t(i)]);
        }
    }
    CHECK(outs[0].size() >= 8192 && outs[1].size() >= 8192);
    double worst = 0;
    for (int i = 0; i < 8192; ++i) worst = std::max(worst, double(std::fabs(outs[0][size_t(i)] - outs[1][size_t(i)])));
    NEAR(worst, 0.0, 1e-6);
    NEAR(outs[0][4132], outs[0][4000], 1e-5);                                   // held to the frame before
    CHECK(20 * std::log10(outs[0][4133 + 441] / outs[0][4132]) < -10);       // released from frame 4133
}

// Stereo samples keep their channels at the centre level per channel; the filter's gain applies; the
// covered rates give the same passband.
static void stereoAndRates() {
    std::vector<int16_t> st(2 * 30000);
    for (int i = 0; i < 30000; ++i) { st[size_t(2 * i)] = 8000; st[size_t(2 * i + 1)] = -4000; }
    for (double sr : {44100.0, 48000.0, 96000.0}) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=1023", st, 2, 40000.f, "100-29000", sr);
        r.core->noteOn(0, 0, 0, 72, 1.0f);
        const auto out = r.run(9600);
        const double l = out[2 * 9000], rr = out[2 * 9000 + 1];
        CHECK(std::isfinite(l) && std::isfinite(rr));
        const double g = std::pow(10.0, -9.43 / 20) * std::pow(10.0, -5.45 / 20) / 32768;
        NEAR(l, 8000 * g, 2e-4);
        NEAR(rr, -4000 * g, 2e-4);
    }
}

// No invalid operation (0/0, a NaN into an integer) on the control path: a decay to the level it starts
// at (the defaults: attack and decay levels 127) ends after one sample, as the fork's, and holds there.
static void equalLevelSegments() {
    Rig r("ampeg_attack=0 ampeg_decay1=40 ampeg_decay2=40 ampeg_release=40", constant(48000, 16384), 1, 48000.f, "100-40000");
    std::feclearexcept(FE_ALL_EXCEPT);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto out = r.run(4800);
    CHECK(!std::fetestexcept(FE_INVALID));
    NEAR(20 * std::log10(out[2 * 4000] / (16384 * kUnit)), 0.0, 0.01);  // sustained at full level
}

// The part's velocity sensitivity (measured: docs/acceptance.md (h)): the note's velocity on the 0-2047
// scale, scale2048(v) x scale2048(depth) / 1024 + 2 (scale2048(offset) - 1024), for the level and for the
// element velocity limits.
static void partVelocity() {
    NEAR(laws::partVelocity2048(64, 64, 64), 1024, 0);    // neutral: as played
    NEAR(laws::partVelocity2048(80, 32, 64), 642, 0);     // depth 32 halves: 1284 / 2
    NEAR(laws::partVelocity2048(1, 64, 96), 1056, 0);     // offset 96 adds 1039
    NEAR(laws::partVelocity2048(127, 0, 127), 2046, 0);   // depth 0: the offset alone
    NEAR(laws::partVelocity2048(100, 64, 0), 0, 0);       // clamped
    NEAR(laws::velocityFrom2048(1023), 63, 0);            // the step at or below: 1023 is velocity 63 (measured)
    NEAR(laws::velocityFrom2048(1024), 64, 0);
    NEAR(laws::velocityFrom2048(2047), 127, 0);
    const char* text = "oscairn-sampler-sound/0\npart vel_offset=96\nsample s\n"
                       "element amp_velsens=32 amp_pan=1\nelement amp_velsens=32 amp_pan=127\n"
                       "region key=0-127 vel=1-63 root=60 element=0 sample=0 loop=100-29000\n"
                       "region key=0-127 vel=64-127 root=60 element=1 sample=0 loop=100-29000\n";
    Rig r(text, constant(30000, 16384), 44100.f, 44100);
    r.core->noteOn(0, 0, 0, 60, 1.0f / 127.0f);
    const auto o = r.run(4410);
    // velocity 1 plays as 1056 (velocity 66): the upper region, on the right, at 40 log10(1056 / 2047) dB
    CHECK(std::fabs(o[2 * 4000]) < 1e-9);
    float pl, pr;
    laws::balanceGains(127, pl, pr);
    const double want = 16384 * kUnit * laws::velocityGain2048({32, 0, 3}, 1056) * pr;
    NEAR(o[2 * 4000 + 1], want, 1e-6);
    CHECK(keySounds(*r.sound, 60, 1));
}

// The element's velocity cross fade (K55): the element's velocity limits (vel_lo, vel_hi) widened by the fade for the
// selection (the expansion widens the regions; in v0 the converter writes them widened), and a straight line in
// amplitude from 0 at the widened edge to 1 at the limit, 1 inside. Two elements split at 64/65, panned apart, so each
// is measured on its own channel. The key banks' own velocity splits inside one element stay hard.
static void velocityCrossFade() {
    const std::string text = "oscairn-sampler-sound/0\nsample s\n"
                             "element ampeg_decay1=127 ampeg_decay2=127 amp_pan=1 vel_hi=64 vel_xfade=10\n"
                             "element ampeg_decay1=127 ampeg_decay2=127 amp_pan=127 vel_lo=65 vel_xfade=10\n"
                             "region key=0-127 vel=1-74 root=60 element=0 sample=0 loop=100-29000\n"
                             "region key=0-127 vel=55-127 root=60 element=1 sample=0 loop=100-29000\n";
    const std::string hard = "oscairn-sampler-sound/0\nsample s\n"
                             "element ampeg_decay1=127 ampeg_decay2=127 amp_pan=1\n"
                             "element ampeg_decay1=127 ampeg_decay2=127 amp_pan=127\n"
                             "region key=0-127 vel=1-64 root=60 element=0 sample=0 loop=100-29000\n"
                             "region key=0-127 vel=65-127 root=60 element=1 sample=0 loop=100-29000\n";
    const double unit = 16384 * kUnit;
    auto play = [&](const std::string& snd, int vel, uint32_t* voices = nullptr) {
        Rig r(snd.c_str(), constant(30000, 16384), 44100.f, 44100);
        r.core->noteOn(0, 0, 0, 60, float(vel) / 127.0f);
        const auto o = r.run(4410);
        if (voices) *voices = r.core->elementVoices();
        return std::pair<double, double>(o[2 * 4000], o[2 * 4000 + 1]);
    };
    // inside its limits an element is at full level; across the widened band it fades in or out
    for (int vel : {1, 32, 54, 55, 64}) {
        const auto p = play(text, vel);
        NEAR(p.first, unit, 1e-6);
        NEAR(p.second, vel <= 55 ? 0.0 : (vel - 55) / 10.0 * unit, 1e-6);
    }
    for (int vel : {65, 70, 74, 75, 127}) {
        const auto p = play(text, vel);
        NEAR(p.second, unit, 1e-6);
        NEAR(p.first, vel >= 74 ? 0.0 : (74 - vel) / 10.0 * unit, 1e-6);
    }
    // without the fade the limits are hard: the lower element ends at 64, the upper starts at 65
    for (int vel : {64, 65}) {
        const auto p = play(hard, vel);
        NEAR(p.first, vel == 64 ? unit : 0.0, 1e-6);
        NEAR(p.second, vel == 65 ? unit : 0.0, 1e-6);
    }
    // one element whose waveform splits at 63/64 (two key banks, the element's limits 1-127): the fade does not
    // reach across the split, so a note near it plays one region at full level
    const std::string split = "oscairn-sampler-sound/0\nsample s\nelement ampeg_decay1=127 ampeg_decay2=127 amp_pan=1 vel_xfade=10\n"
                              "region key=0-127 vel=1-63 root=60 element=0 sample=0 loop=100-29000\n"
                              "region key=0-127 vel=64-127 root=60 element=0 sample=0 loop=100-29000\n";
    for (int vel : {58, 63, 64, 69}) {
        uint32_t n = 0;
        const auto p = play(split, vel, &n);
        CHECK(n == 1);
        NEAR(p.first, unit, 1e-6);
    }
    // the expansion widens the element's limits by the fade, and only those: a bank split inside stays where it is
    std::unique_ptr<SoundData> a(new SoundData), b(new SoundData);
    char err[256] = {};
    KeyBank kb[2] = {{0, 127, 1, 63, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}, {0, 127, 64, 127, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}};
    const char* refs[1] = {"sample:1111111111111111111111111111111111111111111111111111111111111111"};
    WaveformData wd{kb, 2, refs, 1};
    const std::string v1 = "oscairn-sampler-sound/1\nwaveform " + std::string(64, 'a') + "\nelement waveform=1 vel_lo=40 vel_hi=100 vel_xfade=10\n";
    CHECK(readText(v1.c_str(), *a, err, sizeof err) && expand(*a, &wd, *b, err, sizeof err));
    CHECK(b->regions == 2 && b->region[0].loVel == 30 && b->region[0].hiVel == 63 && b->region[1].loVel == 64 && b->region[1].hiVel == 110);
    a->element[0].v[VelLo] = 5; a->element[0].v[VelHi] = 125;  // clipped to 1-127
    CHECK(expand(*a, &wd, *b, err, sizeof err) && b->regions == 2 && b->region[0].loVel == 1 && b->region[1].hiVel == 127);
    a->element[0].v[VelXfade] = 0; a->element[0].v[VelLo] = 40; a->element[0].v[VelHi] = 100;
    CHECK(expand(*a, &wd, *b, err, sizeof err) && b->region[0].loVel == 40 && b->region[1].hiVel == 100);
}

// Key banks that overlap: a key two banks both reach belongs to the later bank, so a note starts one region and
// plays that bank alone (measured: the "Rd 73 Chill" KEYBOARD part, element 3, key 48, issue #19).
static void overlappingKeyBanks() {
    std::unique_ptr<SoundData> a(new SoundData), b(new SoundData);
    char err[256] = {};
    KeyBank kb[2] = {{0, 48, 1, 127, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}, {48, 127, 1, 127, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}};
    const char* refs[1] = {"sample:1111111111111111111111111111111111111111111111111111111111111111"};
    WaveformData wd{kb, 2, refs, 1};
    const std::string v1 = "oscairn-sampler-sound/1\nwaveform " + std::string(64, 'a') + "\nelement waveform=1\n";
    CHECK(readText(v1.c_str(), *a, err, sizeof err) && expand(*a, &wd, *b, err, sizeof err));
    CHECK(b->regions == 2 && b->region[0].loKey == 0 && b->region[0].hiKey == 47 && b->region[1].loKey == 48 && b->region[1].hiKey == 127);
    {
        // with coarse tune the banks serve keys lo - c..hi - c, and so does the boundary
        const std::string v1c = "oscairn-sampler-sound/1\nwaveform " + std::string(64, 'a') + "\nelement waveform=1 coarse=2\n";
        std::unique_ptr<SoundData> ac(new SoundData), bc(new SoundData);
        CHECK(readText(v1c.c_str(), *ac, err, sizeof err) && expand(*ac, &wd, *bc, err, sizeof err));
        CHECK(bc->regions == 2 && bc->region[0].hiKey == 45 && bc->region[1].loKey == 46);
        // velocity layers of each range (canonical order puts the earlier range's second layer between): both earlier
        // layers end below the later range
        KeyBank kl[4] = {{0, 48, 1, 64, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}, {0, 48, 65, 127, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
                         {48, 127, 1, 64, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}, {48, 127, 65, 127, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}};
        WaveformData wl{kl, 4, refs, 1};
        std::unique_ptr<SoundData> bl(new SoundData);
        CHECK(expand(*a, &wl, *bl, err, sizeof err) && bl->regions == 4);
        for (uint32_t i = 0; i < bl->regions; ++i)
            CHECK(bl->region[i].loKey == 0 ? bl->region[i].hiKey == 47 : bl->region[i].loKey == 48 && bl->region[i].hiKey == 127);
    }
    // the note at 48 starts the later bank's region only
    std::vector<int16_t> pcm(size_t(30000 + kGuardPre + kGuardPost), 16384);
    SampleView sv{pcm.data() + kGuardPre, 30000, 1, 44100.f};
    std::vector<SampleView> views(b->regions, sv);
    std::unique_ptr<Compiled> c(new Compiled);  // the heap, as Rig: too large for Windows' 1 MB stack
    CHECK(compile(*b, views.data(), *c, err, sizeof err));
    std::unique_ptr<Core> core(new Core);
    core->prepare(48000);
    core->install(0, c.get());
    core->setGain(0, 1, 0);
    core->noteOn(0, 0, 0, 48, 20 / 127.0f);
    CHECK(core->elementVoices() == 1);
    std::vector<float> L(4800), R(4800);
    core->render(L.data(), R.data(), 4800, 0);
    double sum = 0;
    for (int i = 0; i < 4800; ++i) sum += L[i] * L[i] + R[i] * R[i];
    const double both = 10 * std::log10(sum / (2 * 4800) + 1e-30);
    // the same note with the banks written out as they are (both reaching 48) starts two and is louder
    const std::string v0 = "oscairn-sampler-sound/0\nsample s\nelement ampeg_decay1=127 ampeg_decay2=127\n"
                           "region key=0-48 vel=1-127 root=60 element=0 sample=0 loop=100-29000\n"
                           "region key=48-127 vel=1-127 root=60 element=0 sample=0 loop=100-29000\n";
    Rig r(v0.c_str(), constant(30000, 16384), 44100.f, 44100);
    r.core->noteOn(0, 0, 0, 48, 20 / 127.0f);
    const auto o = r.run(4410);
    double overlap = 0;
    for (int i = 0; i < 4410; ++i) overlap += o[2 * i] * o[2 * i] + o[2 * i + 1] * o[2 * i + 1];
    const double two = 10 * std::log10(overlap / (2 * 4410) + 1e-30);
    CHECK(both < two - 1.0);  // one region, not two
}

// Elements 2-8 with the filter thru play 5.625 dB below element 1 (measured: docs/acceptance.md (i));
// with a filter, the element's number changes nothing.
static void elementNumber() {
    for (int type : {18, 0}) {
        double lv[2];
        for (int number : {1, 2}) {
            const std::string el = "fil_type=" + std::to_string(type) + " fil_cutoff=1023 fil_keyfollow=64 fileg_depth=0 element_number=" + std::to_string(number);
            Rig r(el, constant(48000, 16384), 1, 48000.f, "100-40000");
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(9600);
            lv[number - 1] = o[2 * 9000];
        }
        NEAR(20 * std::log10(lv[1] / lv[0]), type == 18 ? -5.625 : 0.0, 1e-4);
    }
    // a part of more than 8 elements: numbers up to 32 load, and a note starts up to 16 regions (a sound written before
    // the limits grew loads unchanged: sound_format)
    std::string text = "oscairn-sampler-sound/0\nsample s\n";
    for (int e = 0; e < 20; ++e) text += "element ampeg_decay1=127 ampeg_decay2=127 element_number=" + std::to_string(e + 1) + "\n";
    for (int e = 0; e < 20; ++e) text += "region key=0-127 root=60 loop=100-40000 sample=0 element=" + std::to_string(e) + "\n";
    Rig r(text.c_str(), constant(48000, 4000), 48000.f, 48000);
    r.core->noteOn(0, 0, 0, 60, 1.0f);
    r.run(256);
    CHECK(r.core->elementVoices() == 16);
}

// Filter type 21: no section, flat, at a filter's level (the filter gain and the EQ boosts apply, the element's number
// does not). Against the element-1 thru, the band means of the takes in data/measurements/filter-types-2026-12-05b
// (t21_*, u21_*, w21_*; docs/acceptance.md (t)).
static void filterType21() {
    auto level = [](const std::string& el) {
        Rig r(el + " fil_keyfollow=64 fileg_depth=0", constant(48000, 16384), 1, 48000.f, "100-40000");
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        return double(r.run(9600)[2 * 9000]);
    };
    const double thru = level("fil_type=18");
    const struct { const char* el; double db; } cases[] = {
        {"fil_type=21", -5.70}, {"fil_type=21 element_number=2", -5.70}, {"fil_type=21 fil_cutoff=0", -5.70},
        {"fil_type=21 fil_cutoff=1023 fil_resonance=127", -5.70}, {"fil_type=21 fil_gain=255", 3.13}, {"fil_type=21 eq_type=3", 6.31}};
    for (const auto& c : cases) NEAR(20 * std::log10(level(c.el) / thru), c.db, 0.3);
}

// The motion sequence lanes as box sources 18-21 (measured: docs/acceptance.md (z)): a lane that is off reads 0, so a
// unipolar box adds nothing and a bipolar one holds half its swing below; a lane's value moves the box while a note holds.
// The foot switch and the envelope followers stay reported, and a host-owned destination is named as the host's.
static void motionLaneSources() {
    for (int src = 18; src <= 21; ++src)
        for (int pol : {0, 1}) {
            const std::string t = "oscairn-sampler-sound/0\npart box1_src=" + std::to_string(src) + " box1_dst=68 box1_ratio=63 box1_pol=" + std::to_string(pol) +
                                  "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
            Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const double at0 = pol ? -49 : 0;
            struct { float x; double cents; } steps[] = {{-1.f, at0}, {0.5f, at0 + 49}, {1.0f, at0 + 98}, {0.0f, at0}};  // -1: never driven
            for (auto& c : steps) {
                if (c.x >= 0) r.core->setControl(0, src, c.x);
                const double got = sineCents(r.run(22050), 4410, 22050, 441, 44100);
                if (std::fabs(got - c.cents) > 0.6) { ++failures; std::printf("  source %d polarity %d at %.1f: %.2f cents, not %.0f\n", src, pol, c.x, got, c.cents); }
            }
        }
    std::unique_ptr<SoundData> d(new SoundData);
    char err[128];
    Gap g[4];
    auto why = [&](const std::string& part) -> std::string {
        CHECK(readText(("oscairn-sampler-sound/0\nsample s\npart " + part + "\nelement\nregion element=0 sample=0\n").c_str(), *d, err, sizeof err));
        const uint32_t n = notCovered(*d, g, 4);
        CHECK(n <= 1);
        return n ? g[0].why : "";
    };
    auto source = [&](int src) { return why("box1_src=" + std::to_string(src) + " box1_dst=68 box1_ratio=32"); };
    for (int src = 18; src <= 21; ++src) CHECK(source(src).empty());
    CHECK(source(5).find("foot switch") != std::string::npos);
    for (int src : {22, 25, 29, 39}) CHECK(source(src).find("envelope follower") != std::string::npos);
    CHECK(!source(40).empty());
    for (int dst : {1, 48, 50, 51, 55, 374, 377, 378, 379, 381, 392, 400})
        CHECK(why("box1_dst=" + std::to_string(dst) + " box1_ratio=32").find("the host's") != std::string::npos);
    for (int dst : {0, 23, 32, 55}) CHECK(why("plfo_dst1=" + std::to_string(dst) + " plfo_depth1=32").find("the host's") != std::string::npos);
    for (int dst : {24, 31, 56, 63}) { const std::string w = why("plfo_dst1=" + std::to_string(dst) + " plfo_depth1=32"); CHECK(!w.empty() && w.find("the host's") == std::string::npos); }
    // no destination is both the engine's and the host's
    for (int dst = 0; dst <= 413; ++dst) CHECK(laws::boxDest(dst) < 0 || !laws::boxDestHost(dst));
    for (int dst = 0; dst <= 127; ++dst) CHECK(laws::lfoDest(dst) < 0 || !laws::lfoDestHost(dst));
}

// Controller boxes (measured: docs/acceptance.md (l)): the fine tune at the wheel's values, each box truncated
// toward zero before the sum, the sum within the span, the element's switch, the bend as a source; a box on the
// cutoff or the level plays as the static value it lands on.
static void controllerBoxes() {
    const std::string tone = "region key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
    auto rig = [&](const std::string& part, const std::string& el) {
        return std::unique_ptr<Rig>(new Rig(("oscairn-sampler-sound/0\npart " + part + "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 " + el + "\n" + tone).c_str(),
                                            sine(44100, 441, 44100, 16384), 44100.f, 44100));
    };
    struct { const char* part; const char* el; float wheel; double cents; } cases[] = {
        {"box1_dst=68 box1_ratio=63", "", 1.0f, 98}, {"box1_dst=68 box1_ratio=63", "", 64 / 127.f, 49},
        {"box1_dst=68 box1_ratio=63", "", 56 / 127.f, 43}, {"box1_dst=68 box1_ratio=64 box2_dst=68 box2_ratio=64", "", 16 / 127.f, 24},
        {"box1_dst=68 box1_ratio=64 box2_dst=68 box2_ratio=64", "", 1.0f, 100}, {"box1_dst=68 box1_ratio=32 box1_pol=1", "", 0.0f, -25},
        {"box1_dst=67 box1_ratio=-32", "", 64 / 127.f, -600}, {"box1_dst=68 box1_ratio=63", "box_sw1=0", 1.0f, 0},
        {"box1_dst=68 box1_ratio=63 box1_p1=8", "", 64 / 127.f, 16},
    };
    for (auto& c : cases) {
        auto r = rig(c.part, c.el);
        r->core->setModWheel(0, c.wheel);
        r->core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r->run(22050);
        const double got = sineCents(o, 4410, 22050, 441, 44100);
        if (std::fabs(got - c.cents) > 0.6) { ++failures; std::printf("  %s %s wheel %.3f: %.2f cents, the reference %.0f\n", c.part, c.el, c.wheel, got, c.cents); }
    }
    {  // the bend as a source (14-bit / 16) with its own bend range of 2 semitones: 12288 -> +100 + 73 (the reference 173.0)
        auto r = rig("box1_src=0 box1_dst=68 box1_ratio=63", "");
        r->core->setPitchBend(0, 0.5f);
        r->core->noteOn(0, 0, 0, 60, 1.0f);
        NEAR(sineCents(r->run(22050), 4410, 22050, 441, 44100), 173, 0.6);
    }
    // a cutoff box lands on the static index: base 300, ratio +32 at wheel 64 -> 300 + 2048 x 1024 / 8192
    {
        auto a = rig("box1_dst=85 box1_ratio=32", "fil_type=0 fil_cutoff=300 fileg_depth=0"), b = rig("", "fil_type=0 fil_cutoff=556 fileg_depth=0");
        a->core->setModWheel(0, 64 / 127.f);
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        CHECK(a->run(8192) == b->run(8192));
    }
    {   // a level box: 100 - trunc(2048 x 128 / 8192) = 68
        auto a = rig("box1_dst=60 box1_ratio=-16", "amp_level=100"), b = rig("", "amp_level=68");
        a->core->setModWheel(0, 1.0f);
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        const auto x = a->run(8192), y = b->run(8192);
        NEAR(20 * std::log10(rmsOf(x, 4096, 8192) / rmsOf(y, 4096, 8192)), 0.0, 1e-4);
    }
    {   // the filter envelope's depth, read at note-on: 64 + trunc(4096 x 64 / 8192) = 96 (raw +32) at wheel 127, ratio +32; a
        // wheel moved while the note holds changes nothing
        const char* env = "fil_type=0 fil_cutoff=300 fil_keyfollow=64 fileg_hold_level=255 fileg_attack_level=255 fileg_decay1_level=255 fileg_decay2_level=255 ";
        auto a = rig("box1_dst=79 box1_ratio=32", std::string(env) + "fileg_depth=0"), b = rig("", std::string(env) + "fileg_depth=32");
        a->core->setModWheel(0, 1.0f);
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        CHECK(a->run(8192) == b->run(8192));
        a->core->setModWheel(0, 0.0f);
        CHECK(a->run(8192) == b->run(8192));
    }
    {   // filter cutoff scaling: offsets of +64 at every break point move cutoff 512 by 3.125 x 64 = 200 index steps; -64 to
        // +64 between break points 36 and 48 is 0 at key 42
        auto a = rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64 fil_scaling_offset1=64 fil_scaling_offset2=64 fil_scaling_offset3=64 fil_scaling_offset4=64");
        auto b = rig("", "fil_type=0 fil_cutoff=712 fil_keyfollow=64");
        auto c = rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64 fil_scaling_offset1=-64 fil_scaling_offset2=64");
        auto d = rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64");
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        for (auto* x : {c.get(), d.get()}) x->core->noteOn(0, 0, 0, 42, 1.0f);
        CHECK(a->run(8192) == b->run(8192));
        CHECK(c->run(8192) == d->run(8192));
    }
    {   // the amplitude envelope's attack (read at note-on) and release (read at the note-off) boxes, span 128: the wheel at 127
        // through ratio -16 takes attack 80 to 48, through +16 release 40 to 72
        auto a = rig("box1_dst=75 box1_ratio=-16 box2_dst=78 box2_ratio=16", "ampeg_attack=80 ampeg_release=40"), b = rig("", "ampeg_attack=48 ampeg_release=72");
        a->core->setModWheel(0, 1.0f);
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        CHECK(a->run(22050) == b->run(22050));
        for (auto* x : {a.get(), b.get()}) x->core->noteOff(0);
        CHECK(a->run(22050) == b->run(22050));
    }
    {   // the filter envelope's attack (destination 81) and decay 1 (82) boxes, span 128, read at note-on: the takes
        // (data/measurements/box-dest-81-82-2026-12-05) at base 32 read ratio +16 at wheel 64 as +16 steps, +32 at wheel 64
        // and +16 at wheel 127 as +32, the wheel at 0 as nothing; a static index is the same sound
        const char* env = "fil_type=0 fil_cutoff=200 fil_keyfollow=64 fileg_depth=32 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=0 fileg_decay2_level=0 ";
        struct { int dst; int ratio; float wheel; int steps; } cases[] = {
            {81, 16, 64 / 127.f, 16}, {81, 32, 64 / 127.f, 32}, {81, 16, 1.0f, 32}, {81, 16, 0.0f, 0},
            {82, 16, 64 / 127.f, 16}, {82, 32, 64 / 127.f, 32}, {82, 16, 1.0f, 32}, {82, 16, 0.0f, 0}};
        for (auto& c : cases) {
            auto a = rig("box1_dst=" + std::to_string(c.dst) + " box1_ratio=" + std::to_string(c.ratio),
                         std::string(env) + "fileg_attack=" + (c.dst == 81 ? "32" : "0") + " fileg_decay1=" + (c.dst == 82 ? "32" : "0"));
            auto b = rig("", std::string(env) + "fileg_attack=" + (c.dst == 81 ? std::to_string(32 + c.steps) : "0") +
                                 " fileg_decay1=" + (c.dst == 82 ? std::to_string(32 + c.steps) : "0"));
            a->core->setModWheel(0, c.wheel);
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            CHECK(a->run(44100) == b->run(44100));
        }
        // two boxes on 81 sum (16 + 16 at wheel 64 from base 32: index 64; the takes' esp4/b81x2_a32_w064), and past 127
        // the time plays as 127 (32 + 32 at wheel 127 from base 120; not measured: the byte plus the box
        // sum clamps; the time scaling clamps too, so this case holds without the clamp in cenv)
        const std::string two = "box1_dst=81 box1_ratio=16 box2_src=1 box2_dst=81 box2_ratio=16";
        struct { int base; float wheel; int steady; } sums[] = {{32, 64 / 127.f, 64}, {120, 1.0f, 127}};
        for (auto& c : sums) {
            auto a = rig(two, std::string(env) + "fileg_attack=" + std::to_string(c.base) + " fileg_decay1=0");
            auto b = rig("", std::string(env) + "fileg_attack=" + std::to_string(c.steady) + " fileg_decay1=0");
            a->core->setModWheel(0, c.wheel);
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            CHECK(a->run(44100) == b->run(44100));
        }
    }
    {   // the amplitude envelope's decay 1 (destination 76) and decay 2 (77) boxes, span 128, read at note-on: a box at
        // ratio +16 at wheel 64 and +32 at wheel 64 or +16 at 127 plays as the static index 16 or 32 steps higher, the
        // wheel at 0 as the base; two boxes on one destination sum; a static index is the same sound
        const char* env = "ampeg_attack=0 ampeg_decay1=32 ampeg_decay2=32 ampeg_decay1_level=0 ampeg_decay2_level=0 ";
        // 77: decay 1 holds the level (127) so that decay 2's time alone shapes the fall (a decay 2 between equal levels is silent)
        const char* env77 = "ampeg_attack=0 ampeg_decay1=0 ampeg_decay2=32 ampeg_decay1_level=127 ampeg_decay2_level=0 ";
        struct { int dst; int ratio; float wheel; int steps; } cases[] = {
            {76, 16, 64 / 127.f, 16}, {76, 32, 64 / 127.f, 32}, {76, 16, 1.0f, 32}, {76, 16, 0.0f, 0},
            {77, 16, 64 / 127.f, 16}, {77, 32, 64 / 127.f, 32}, {77, 16, 1.0f, 32}, {77, 16, 0.0f, 0}};
        for (auto& c : cases) {
            const std::string base = c.dst == 76 ? env : env77;
            auto a = rig("box1_dst=" + std::to_string(c.dst) + " box1_ratio=" + std::to_string(c.ratio), base);
            auto b = rig("", base + (c.dst == 76 ? "ampeg_decay1=" : "ampeg_decay2=") + std::to_string(32 + c.steps));
            a->core->setModWheel(0, c.wheel);
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            CHECK(a->run(44100) == b->run(44100));
        }
        // two boxes on 76 sum (16 + 16 at wheel 64 from base 32: index 64)
        {
            const std::string two = "box1_dst=76 box1_ratio=16 box2_src=1 box2_dst=76 box2_ratio=16";
            auto a = rig(two, std::string(env) + "ampeg_decay1=32 ampeg_decay2=32");
            auto b = rig("", std::string(env) + "ampeg_decay1=64 ampeg_decay2=32");
            a->core->setModWheel(0, 64 / 127.f);
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            CHECK(a->run(44100) == b->run(44100));
        }
    }
    {   // the filter envelope's decay 2 (destination 83) box, span 128, read at note-on: the same cases as 81 and 82
        const char* env = "fil_type=0 fil_cutoff=200 fil_keyfollow=64 fileg_depth=32 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=255 fileg_decay2_level=0 fileg_attack=0 fileg_decay1=0 ";
        struct { int ratio; float wheel; int steps; } cases[] = {
            {16, 64 / 127.f, 16}, {32, 64 / 127.f, 32}, {16, 1.0f, 32}, {16, 0.0f, 0}};
        for (auto& c : cases) {
            auto a = rig("box1_dst=83 box1_ratio=" + std::to_string(c.ratio), std::string(env) + "fileg_decay2=32");
            auto b = rig("", std::string(env) + "fileg_decay2=" + std::to_string(32 + c.steps));
            a->core->setModWheel(0, c.wheel);
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            CHECK(a->run(44100) == b->run(44100));
        }
    }
    {   // the filter envelope's release time (destination 84) box, span 128, read at the note-off: the wheel moved while
        // the note holds is the value the release uses (as 78), and the static index it lands on is the same sound
        const char* env = "fil_type=0 fil_cutoff=300 fil_keyfollow=64 fileg_depth=63 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=0 fileg_decay2_level=0 fileg_release_level=0 fileg_attack=64 fileg_hold=0 fileg_decay1=0 fileg_decay2=0 fileg_release=127 ";
        struct { int ratio; float wheel; int steps; } cases[] = {
            {16, 64 / 127.f, 16}, {32, 64 / 127.f, 32}, {16, 1.0f, 32}, {16, 0.0f, 0}};
        for (auto& c : cases) {
            auto a = rig("box1_dst=84 box1_ratio=" + std::to_string(c.ratio), std::string(env) + "fileg_release=64");
            auto b = rig("", std::string(env) + "fileg_release=" + std::to_string(64 + c.steps));
            for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
            a->core->setModWheel(0, c.wheel);  // the wheel moves while the note holds, before the note-off
            for (auto* x : {a.get(), b.get()}) x->run(4410);
            for (auto* x : {a.get(), b.get()}) x->core->noteOff(0);
            CHECK(a->run(44100) == b->run(44100));
        }
        // the wheel at 64 at the note-on and at 0 at the note-off leaves the base: the value at the note-off counts
        auto a = rig("box1_dst=84 box1_ratio=16", std::string(env) + "fileg_release=64");
        auto b = rig("", std::string(env) + "fileg_release=64");
        a->core->setModWheel(0, 64 / 127.f);
        for (auto* x : {a.get(), b.get()}) x->core->noteOn(0, 0, 0, 60, 1.0f);
        a->core->setModWheel(0, 0.0f);
        for (auto* x : {a.get(), b.get()}) x->run(4410);
        for (auto* x : {a.get(), b.get()}) x->core->noteOff(0);
        CHECK(a->run(44100) == b->run(44100));
    }
}

// Box source 2 (channel pressure; measured 2026-12-05, data/measurements/box-source-2-2026-12-05): pressure enters a
// box through the same map as the wheel (acceptance (l)) and moves it while the note holds. The fine tune at ratio +63
// reads the law's cents at the takes' values, and the sound is not reported by notCovered().
static void boxSource2Pressure() {
    const std::string tone = "region key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
    auto rig = [&](const std::string& part, double sr) {
        return std::unique_ptr<Rig>(new Rig(("oscairn-sampler-sound/0\npart " + part + "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n" + tone).c_str(),
                                            sine(44100, 441, 44100, 16384), 44100.f, sr));
    };
    // the takes' values and the law's cents (acceptance (l): c = 8 v up to 64, then 512 + (v - 64) x 512 / 63; output
    // (c + o - 1024) x ratio / 8, o 1024 unipolar; the fine tune moves by trunc(output x 100 / 8192))
    const int values[] = {0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88, 96, 104, 112, 120, 127};
    const double cents[] = {0, 6, 12, 18, 24, 30, 36, 43, 49, 55, 61, 67, 74, 80, 86, 92, 98};
    for (double sr : {44100.0, 96000.0})  // the law is in cents: the same at another host rate
        for (int k = 0; k < 17; ++k) {
            auto r = rig("box1_src=2 box1_dst=68 box1_ratio=63", sr);
            r->core->setSource(0, 2, float(values[k]) / 127.0f);
            r->core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r->run(22050);
            const double got = sineCents(o, 4410, 22050, 441, sr);
            if (std::fabs(got - cents[k]) > 0.6) { ++failures; std::printf("  pressure %d at %.0f Hz: %.2f cents, the law %.0f\n", values[k], sr, got, cents[k]); }
        }
    {   // covered: notCovered() reports nothing for a box on source 2
        std::unique_ptr<SoundData> d(new SoundData);
        char err[256];
        CHECK(readText("oscairn-sampler-sound/0\npart box1_src=2 box1_dst=68 box1_ratio=63\nsample s\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        Gap g[16];
        CHECK(notCovered(*d, g, 16) == 0);
    }
}

// The box curves (core/curves.inc, measured at the wheel's 128 values): through the controllers' map each lands on its values
// at the wheel's values, straight between; against the published numbers (each curve's sum over the 128 values, and points the
// three engines' tests read alike); the linear curve as before; a curve not measured still reported, a measured one not.
static void boxCurves() {
    const struct { int type, p1, p2; long sum; } published[] = {
        {0, 0, 0, 121352}, {0, 1, 0, 109136}, {0, 2, 0, 97497}, {0, 3, 0, 88232}, {0, 4, 0, 77913}, {0, 6, 0, 52733}, {0, 7, 0, 42455},
        {0, 8, 0, 33265}, {0, 9, 0, 21722}, {0, 10, 0, 9633}, {1, 0, 0, 81977}, {1, 2, 0, 76181}, {1, 3, 0, 72668}, {1, 4, 0, 69063},
        {1, 6, 0, 61567}, {1, 7, 0, 57973}, {2, 0, 2, 113591}, {2, 0, 3, 105362}, {2, 0, 4, 97134}, {2, 1, 2, 107159},
        {2, 2, 0, 104448}, {2, 2, 1, 103865}, {2, 2, 2, 100738}, {2, 2, 3, 92510}, {2, 3, 1, 91064}, {2, 4, 1, 78265},
        {2, 5, 1, 65464}, {2, 5, 2, 65392}, {2, 5, 4, 65249}, {2, 6, 1, 52665}, {2, 6, 2, 52593}, {2, 6, 3, 52521}, {2, 6, 4, 59133},
        {2, 7, 2, 39792}, {2, 7, 3, 44619}, {2, 8, 1, 27065}, {2, 8, 2, 30082}, {2, 8, 3, 38238}, {2, 8, 4, 46392}, {2, 9, 1, 15552},
        {2, 9, 2, 23708}, {2, 9, 3, 31864}, {2, 9, 4, 40019}, {2, 10, 1, 9180}, {2, 10, 2, 17335}, {2, 10, 3, 25490},
        {2, 10, 4, 33646}, {3, 1, 0, -119685}, {3, 2, 0, -114253}, {3, 4, 0, -101574}, {3, 5, 0, -94336}, {3, 6, 0, -95326},
        {3, 7, 0, -96053}, {4, 0, 0, -54046}, {4, 2, 0, -7446}, {4, 6, 0, 75917}, {4, 7, 0, 86689}, {4, 8, 0, 97965}, {4, 9, 0, 108838},
        {9, 0, 0, 66393}, {10, 0, 0, 65116}, {10, 12, 0, -65184}, {11, 1, 0, 11264}, {11, 8, 0, 10240}, {14, 0, 0, -44930},
        {15, 0, 0, 67285}, {16, 2, 0, -108110}, {16, 3, 0, -106815}, {16, 4, 0, -99736}, {16, 6, 0, -91252}, {16, 7, 0, -86389},
        {16, 8, 0, -79372}, {16, 9, 0, -72416}, {16, 10, 0, -68537}, {17, 0, 0, 0}, {18, 4, 0, 83552}, {18, 7, 0, 43916},
        {18, 8, 0, 27333}, {19, 0, 0, 65024}, {19, 1, 0, 65024}, {19, 2, 0, 65152}};
    std::vector<int> ids;
    for (const auto& c : published) {
        const int id = laws::boxCurve(0, c.type, c.p1, c.p2);
        long sum = 0;
        for (int v = 0; v < 128 && id > 0; ++v) sum += long(laws::boxCurveAt(id, laws::boxSource(v)));
        ids.push_back(id);
        if (id <= 0 || sum != c.sum) { ++failures; std::printf("  curve (%d, %d, %d): id %d, sum %ld\n", c.type, c.p1, c.p2, id, sum); }
    }
    for (size_t k = 0; k < ids.size(); ++k) CHECK(ids[k] == int(k) + 1);  // every row once
    CHECK(laws::boxCurve(0, 0, 11, 0) < 0);
    auto at = [](int type, int p1, int p2, int v) { return laws::boxCurveAt(laws::boxCurve(0, type, p1, p2), laws::boxSource(v)); };
    CHECK(at(0, 8, 0, 0) == 0 && at(0, 8, 0, 32) == 64 && at(0, 8, 0, 64) == 171 && at(0, 8, 0, 96) == 390);
    CHECK(at(0, 1, 0, 8) == 433 && at(0, 1, 0, 64) == 939 && at(0, 1, 0, 120) == 1019);
    CHECK(at(2, 6, 1, 56) == 0 && at(2, 6, 1, 64) == 128 && at(2, 6, 1, 72) == 384 && at(2, 6, 1, 127) == 1024);
    CHECK(at(3, 1, 0, 8) == -367 && at(3, 1, 0, 32) == -1024 && at(3, 1, 0, 127) == -1024);
    CHECK(at(10, 0, 0, 0) == 0 && at(10, 0, 0, 64) == 1024 && at(10, 0, 0, 120) == 103);
    CHECK(at(18, 4, 0, 16) == 341 && at(18, 4, 0, 31) == 341 && at(18, 4, 0, 32) == 541 && at(17, 0, 0, 100) == 0);
    // measured later: a jagged one, a window, a triangle, a falling one whose top is 0, one flattening at about half, a ramp
    CHECK(at(16, 9, 0, 8) == -244 && at(16, 9, 0, 16) == -920 && at(16, 9, 0, 24) == -220 && at(16, 9, 0, 64) == -318);
    CHECK(at(11, 1, 0, 10) == 0 && at(11, 1, 0, 11) == 1024 && at(11, 1, 0, 21) == 1024 && at(11, 1, 0, 22) == 0);
    CHECK(at(14, 0, 0, 32) == -261 && at(14, 0, 0, 63) == -1024 && at(14, 0, 0, 64) == -1024 && at(14, 0, 0, 96) == -261);
    CHECK(at(4, 0, 0, 64) == -424 && at(4, 0, 0, 126) == -1017 && at(4, 0, 0, 127) == 0);
    CHECK(at(15, 0, 0, 1) == 242 && at(15, 0, 0, 64) == 548 && at(15, 0, 0, 127) == 552);
    CHECK(at(2, 3, 1, 0) == 0 && at(2, 3, 1, 32) == 304 && at(2, 3, 1, 48) == 812 && at(2, 3, 1, 64) == 1024);
    CHECK(laws::boxCurve(0, 3, 1, 7) == laws::boxCurve(0, 3, 1, 0));  // parameter 2 counts for type 2 only
    const int i = laws::boxCurve(0, 0, 8, 0);  // halfway between the wheel's 64 and 65 (c 512 and 520)
    CHECK(laws::boxCurveAt(i, 516) == (laws::boxCurveAt(i, 512) + laws::boxCurveAt(i, 520)) / 2);
    CHECK(laws::boxCurve(0, 0, 5, 0) == 0 && laws::boxCurveAt(0, 516.5f) == 516.5f && laws::boxCurveAt(0, 1024) == 1024);  // linear
    const int c50 = laws::boxCurve(0, 5, 0, 0);
    CHECK(c50 == 82 && laws::boxCurveAt(c50, 0) == 512 && laws::boxCurveAt(c50, laws::boxSource(32)) == 1024 && laws::boxCurveAt(c50, laws::boxSource(96)) == 0 && laws::boxCurveAt(c50, 1024) == 512);
    // 63 additional bank-0 curves used across the stock sample parts (issue #88)
    const struct { int type, p1, p2; long sum; } stockAdded[] = {
        {1, 1, 0, 79181}, {1, 5, 0, 65249}, {1, 9, 0, 51501}, {1, 10, 0, 48731}, {2, 0, 0, 130048}, {2, 0, 1, 121820},
        {2, 1, 0, 116736}, {2, 1, 1, 115387}, {2, 1, 3, 98931}, {2, 1, 4, 90702}, {2, 2, 4, 84280}, {2, 3, 0, 91136},
        {2, 3, 2, 90992}, {2, 3, 3, 86062}, {2, 4, 0, 78848}, {2, 4, 2, 78193}, {2, 5, 0, 65536}, {2, 5, 3, 65321},
        {2, 7, 0, 39936}, {2, 7, 1, 39860}, {2, 7, 4, 52774}, {2, 8, 0, 27648}, {2, 9, 0, 14336}, {2, 10, 0, 2045},
        {3, 0, 0, 7772}, {3, 3, 0, 22291}, {3, 8, 0, 34739}, {3, 9, 0, 34528}, {3, 10, 0, 34432}, {4, 10, 0, 119761},
        {5, 1, 0, 52052}, {5, 3, 0, 48046}, {5, 6, 0, 51795}, {5, 7, 0, 59826}, {6, 1, 0, 52529}, {6, 10, 0, 78770},
        {8, 0, 0, 67802}, {8, 4, 0, 66609}, {11, 0, 0, 11264}, {11, 2, 0, 10240}, {11, 3, 0, 11264}, {11, 4, 0, 11264},
        {11, 5, 0, 10240}, {11, 6, 0, 11264}, {11, 7, 0, 11264}, {11, 9, 0, 11264}, {12, 1, 0, 124011}, {12, 2, 0, 118084},
        {12, 4, 0, 105837}, {13, 0, 0, 67762}, {13, 2, 0, 67694}, {13, 3, 0, 67592}, {13, 7, 0, 67445}, {13, 8, 0, 67458},
        {13, 9, 0, 67358}, {14, 1, 0, 85943}, {15, 1, 0, 69997}, {15, 4, 0, 70179}, {16, 0, 0, 13181}, {16, 5, 0, 33449},
        {18, 1, 0, 112254}, {18, 5, 0, 69191}, {19, 3, 0, 65230}};
    for (size_t k = 0; k < sizeof stockAdded / sizeof stockAdded[0]; ++k) {
        const auto& c = stockAdded[k];
        const int id = laws::boxCurve(0, c.type, c.p1, c.p2);
        long sum = 0;
        for (int v = 0; v < 128 && id > 0; ++v) sum += long(laws::boxCurveAt(id, laws::boxSource(v)));
        if (id != 83 + int(k) || sum != c.sum) { ++failures; std::printf("  curve (%d, %d, %d): id %d, sum %ld\n", c.type, c.p1, c.p2, id, sum); }
    }
    CHECK(at(3, 8, 0, 0) == 1024 && at(3, 8, 0, 32) == 588 && at(3, 8, 0, 127) == 0);
    CHECK(at(19, 3, 0, 0) == 0 && at(19, 3, 0, 64) == 512 && at(19, 3, 0, 127) == 1024);
    CHECK(laws::boxCurve(0, 19, 3, 0) == 145);  // >127: must not sign-overflow in Compiled::Box::curve
    CHECK(laws::boxCurve(0, 5, 2, 0) < 0 && laws::boxCurve(0, 2, 0, 5) < 0 && laws::boxCurve(1, 0, 8, 0) < 0);  // not measured
    std::unique_ptr<SoundData> d(new SoundData);
    char err[256];
    CHECK(readText(kPad, *d, err, sizeof err));
    Gap g[16];
    d->part[PartBox1Dst] = 68; d->part[PartBox1Ratio] = 63; d->part[PartBox1Curve] = 3; d->part[PartBox1P1] = 1;
    CHECK(notCovered(*d, g, 16) == 0);
    d->part[PartBox1Curve] = 5; d->part[PartBox1P1] = 0;
    CHECK(notCovered(*d, g, 16) == 0);
    d->part[PartBox1Curve] = 5; d->part[PartBox1P1] = 1;
    CHECK(notCovered(*d, g, 16) == 0);
    d->part[PartBox1Curve] = 19; d->part[PartBox1P1] = 3;
    CHECK(notCovered(*d, g, 16) == 0);
    d->part[PartBox1Curve] = 5; d->part[PartBox1P1] = 2;
    CHECK(notCovered(*d, g, 16) == 1 && g[0].param == PartBox1Curve && g[0].part);
}

// A one-shot region (no loop) whose sample (2000 frames) ends before the note and before its release: the voice ends at
// the sample's end, as a normal element and as a key-off element, in blocks of 128, 96, 64 and 32 frames.
static void oneShotEnds() {
    for (int block : {128, 96, 64, 32})
        for (const char* el : {"ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127", "ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127 xa_control=2"}) {
            Rig r(el, sine(2000, 441, 44100, 16384), 1, 44100.f, nullptr, 44100);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            r.run(4410, block);
            r.core->noteOff(0);
            r.run(44100, block);
            if (r.core->voiceCount() != 0 || r.core->elementVoices() != 0) { ++failures; std::printf("  %s, blocks of %d: %u voices\n", el, block, r.core->voiceCount()); }
        }
}

// A voice is never cut while it is heard: its filter and element EQ ring on past its envelope's end (here a short
// release's ramp to zero), so it ends with its output below -96 dBFS or at the end of a fade.
static void noCutAtTheEnd() {
    for (int block : {128, 37}) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=29 fil_type=4 fil_resonance=16 fil_hpf_cutoff=321 eq_freq1=95 eq_gain1=78",
              sine(44100, 261.63, 44100, 16384), 1, 44100.f, "0-44100");
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(4800, block);
        r.core->noteOff(0);
        const auto rel = r.run(4800, block);
        CHECK(!r.core->voice(0).sounding);
        long last = -1;
        for (long i = 0; i < 4800; ++i) if (rel[size_t(2 * i)] != 0) last = i;
        if (last < 32) { CHECK(last >= 32); continue; }
        double before = 0;  // the level a control step earlier
        for (long i = last - 32; i < last - 16; ++i) before = std::max(before, double(std::fabs(rel[size_t(2 * i)])));
        const double end = std::fabs(rel[size_t(2 * last)]);
        if (!(end < std::pow(10.0, -96.0 / 20) || end <= before / 8)) { ++failures; std::printf("  blocks of %d: cut at %.1f dBFS (%.1f dBFS a step before)\n", block, 20 * std::log10(end), 20 * std::log10(before)); }
    }
    // a one-shot fading out past its sample's end reads nothing past its guard frames: in memory and streamed, transposed
    // up to 43 semitones, it ends and is not shed
    for (int key : {60, 84, 103})
        for (bool streamed : {false, true}) {
            Rig r("ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=600", sine(30000, 261.63, 44100, 16384), 1, 44100.f, nullptr);
            if (streamed) r.stream(4096);
            r.core->noteOn(0, 0, 0, key, 0.8f);
            r.run(40000, 128, {37, 90});
            CHECK(!r.core->voice(0).sounding && r.core->streamSheds() == 0);
        }
}

// The part LFO (measured): a square on the pitch at depth 64 swings +-112 cents at speed 40's rate, starting at its note
// after kPartLfoLag; on the level at depth 32 its low half plays 32 level steps down; on the pan at depth 16 the far side
// as the balance law at 34 steps; an element's switch for the slot keeps it out; each-on notes run their own oscillators,
// first-on ones share one.
static void partLfo() {
    auto text = [](const std::string& part, const std::string& el) {
        return "oscairn-sampler-sound/0\npart " + part + "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 " + el +
               "\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
    };
    const double hz = laws::partLfoHz(40), per = 44100 / hz;  // frames a cycle (about 26,800)
    NEAR(hz, 1.6459, 0.003);  // measured 1.6459
    {
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64", "");
        Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        const int lag = int(laws::kPartLfoLag * 44100);
        NEAR(sineCents(o, lag + int(0.1 * per), lag + int(0.4 * per), 441, 44100), 112.0, 0.5);
        NEAR(sineCents(o, lag + int(0.6 * per), lag + int(0.9 * per), 441, 44100), -112.0, 0.5);
    }
    {   // the element's switch for slot 1 off: no motion
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64", "plfo_box_sw1=0");
        Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        NEAR(sineCents(o, int(0.6 * per), int(0.9 * per), 441, 44100), 0.0, 0.2);
    }
    {   // level and pan
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=32 plfo_dst2=68 plfo_depth2=16", "");
        Rig r(t.c_str(), constant(44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        const size_t hi = size_t(0.25 * per), lo = size_t(0.75 * per);
        float far34 = 0, near34 = 0;
        laws::balanceGains(64 + 34, far34, near34);
        NEAR(o[2 * hi] / (16384 * kUnit), far34, 1e-3);         // left, the pan to the right; level up at its top (127)
        NEAR(o[2 * hi + 1] / (16384 * kUnit), 1.0, 1e-3);
        NEAR(o[2 * lo + 1] / (16384 * kUnit), laws::levelGain(95) * far34, 1e-3);  // right, the pan to the left, 32 steps down
    }
    {   // the element's depth ratio 0 takes a level slot out: bit-identical to depth 0
        std::vector<float> out[2];
        for (int k = 0; k < 2; ++k) {
            const std::string t = text(k ? "plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=0" : "plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=127", k ? "" : "plfo_ratio1=0");
            Rig r(t.c_str(), constant(44100, 16384), 44100.f, 44100);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(44100);
            out[k].assign(o.begin(), o.end());
        }
        CHECK(out[0] == out[1]);
    }
    {   // the envelope: nothing during a delay of 64 (0.45 s); with a hold of 48 (0.20 s) and no fade out, nothing after it
        for (const char* env : {"plfo_delay=64", "plfo_hold=48 plfo_fade_out=0"}) {
            const std::string t = text(std::string("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 ") + env, "");
            Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(44100);
            const bool delay = env[5] == 'd';
            NEAR(laws::partLfoTime(64), 0.452, 0.002);
            NEAR(sineCents(o, int((delay ? 0.06 : 0.62) * 44100), int((delay ? 0.24 : 0.80) * 44100), 441, 44100), 0.0, 0.2);
            if (delay) NEAR(sineCents(o, int(0.47 * 44100), int(0.60 * 44100), 441, 44100), -112.0, 0.5);  // past it: from the start's phase
        }
    }
    {   // the element's depth ratio: 0 keeps a cutoff slot still, a pitch slot plays on
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 plfo_dst2=66 plfo_depth2=64", "fil_type=0 fil_cutoff=512 plfo_ratio1=0 plfo_ratio2=0");
        Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        const int lag = int(laws::kPartLfoLag * 44100);
        NEAR(sineCents(o, lag + int(0.6 * per), lag + int(0.9 * per), 441, 44100), -112.0, 0.5);
        double lo = 1e9, hi = 0;  // the 441 Hz tone's level through cutoff 512 stays put across the cycle
        for (int k = 0; k < 8; ++k) {
            double s2 = 0; const int a = 4410 + k * 3000;
            for (int i = a; i < a + 1000; ++i) s2 += double(o[size_t(2 * i)]) * o[size_t(2 * i)];
            lo = std::min(lo, s2); hi = std::max(hi, s2);
        }
        NEAR(10 * std::log10(hi / lo), 0.0, 0.3);
    }
    {   // a box on slot 1's depth (destination 57): the wheel at 32 through ratio +127 makes depth 64 of depth 0
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=0 box1_src=1 box1_dst=57 box1_ratio=127", "");
        Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->setModWheel(0, 32 / 127.f);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        const int lag = int(laws::kPartLfoLag * 44100);
        NEAR(sineCents(o, lag + int(0.6 * per), lag + int(0.9 * per), 441, 44100), -112.0, 0.5);
    }
    for (int reset : {1, 2}) {  // a second note half a cycle later: its own phase (each on) or the first note's (first on)
        const std::string t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 plfo_keyon_reset=" + std::to_string(reset), "");
        Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(long(per / 2) / 128 * 128);
        if (reset == 1) r.core->kill(0);  // (first on: the first note still held, both play the one oscillator)
        r.core->noteOn(1, 0, 0, 60, 1.0f);
        const auto o = r.run(22050);
        const int lag = int(laws::kPartLfoLag * 44100);
        const double c = sineCents(o, lag + 1000, lag + 4000, 441, 44100);
        if (reset == 1) NEAR(c, 112.0, 0.5); else NEAR(c, -112.0, 0.5);
    }
}

// The part LFO's tempo sync: one cycle a note length of the reference's list (16th ... 4thX64 at 5-24); a quarter-note
// slot (11) swings once a second at 60 bpm and three times at 180; the free speed is not read while sync is on.
static void partLfoTempoSync() {
    NEAR(laws::partLfoTempoRate(5), 4.0, 1e-6);         // 16th
    NEAR(laws::partLfoTempoRate(6), 3.0, 1e-6);         // 8th triplet
    NEAR(laws::partLfoTempoRate(7), 1 / 0.375, 1e-5);   // dotted 16th
    NEAR(laws::partLfoTempoRate(11), 1.0, 1e-6);        // quarter
    NEAR(laws::partLfoTempoRate(13), 1 / 1.5, 1e-6);    // dotted quarter
    NEAR(laws::partLfoTempoRate(16), 1 / 3.0, 1e-6);    // dotted half
    NEAR(laws::partLfoTempoRate(17), 0.25, 1e-6);       // 4thX4
    NEAR(laws::partLfoTempoRate(24), 1 / 64.0, 1e-7);   // 4thX64
    NEAR(laws::partLfoTempoRate(0), 4.0, 1e-6);         // below the list: the 16th
    auto text = [](const std::string& part) {
        return "oscairn-sampler-sound/0\npart " + part + "\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n"
               "region key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
    };
    const auto high = [](const std::vector<float>& o, int from, int to) { return sineCents(o, from, to, 441, 44100) > 0; };
    for (double bpm : {60.0, 180.0}) {  // the square's sign changes twice a cycle
        Rig r(text("plfo_wave=6 plfo_tempo_sync=1 plfo_tempo_speed=11 plfo_dst1=65 plfo_depth1=64").c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setTempo(bpm);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(44100);
        int changes = 0;
        bool was = high(o, 0, 1024);
        for (int at = 1024; at + 1024 < 44100; at += 1024) { const bool now = high(o, at, at + 1024); changes += now != was; was = now; }
        NEAR(changes, 2.0 * bpm / 60.0, 1.0);
    }
    {   // the free speed is not read while sync is on: the same sound at speed 0 and at 63 is bit-identical
        std::vector<float> out[2];
        for (int k = 0; k < 2; ++k) {
            const std::string t = text(std::string("plfo_wave=6 plfo_tempo_sync=1 plfo_tempo_speed=11 plfo_speed=") + (k ? "63" : "0") + " plfo_dst1=65 plfo_depth1=64");
            Rig r(t.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
            r.core->setTempo(90);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(44100);
            out[k].assign(o.begin(), o.end());
        }
        CHECK(out[0] == out[1]);
    }
}

// Element selection (the fork's law): cycle per group in element order, random per group about evenly, the switch modes by
// the part's switches 1 and 2, legato never in a poly part. Each element at its own level tells which one played.
static void elementSelection() {
    auto sound = [](const std::vector<std::pair<int, int>>& els) {  // (trigger mode, group) per element, levels 127, 100, 70, 40
        static const int lv[4] = {127, 100, 70, 40};
        std::string t = "oscairn-sampler-sound/0\nsample s\n";
        for (size_t e = 0; e < els.size(); ++e)
            t += "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_level=" + std::to_string(lv[e]) + " xa_control=" + std::to_string(els[e].first) +
                 " element_group=" + std::to_string(els[e].second) + " element_number=" + std::to_string(e + 1) + "\n";
        for (size_t e = 0; e < els.size(); ++e) t += "region key=0-127 root=60 element=" + std::to_string(e) + " sample=0 loop=0-4410\n";
        return t;
    };
    // which elements a note plays: a bit per element, from the summed level (the levels' gains are far apart)
    auto played = [](Rig& r, int n) {
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(256);
        const double got = o[400] / (16384 * kUnit);
        int best = -1; double err = 1e9;
        for (int m = 0; m < 1 << n; ++m) {
            static const int lv[4] = {127, 100, 70, 40};
            double sum = 0;
            for (int e = 0; e < n; ++e) if (m >> e & 1) sum += laws::levelGain(lv[e]) * (e ? std::pow(10.0, laws::kThruElementDb / 20) : 1.0);
            if (std::fabs(sum - got) < err) { err = std::fabs(sum - got); best = m; }
        }
        return best;
    };
    {   // three cycle elements in group 1 and a normal one in group 2
        const std::string t = sound({{3, 1}, {3, 1}, {3, 1}, {0, 2}});
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        for (int k = 0; k < 7; ++k) CHECK(played(r, 4) == (8 | 1 << (k % 3)));
    }
    {   // switch modes: off / switch 1 / switch 2, and a legato element that never plays
        const std::string t = sound({{5, 1}, {6, 1}, {7, 1}, {1, 1}});
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        CHECK(played(r, 4) == 1);
        r.core->setControl(0, 16, 1.0f);
        CHECK(played(r, 4) == 2);
        r.core->setControl(0, 17, 1.0f);
        CHECK(played(r, 4) == 6);
    }
    {   // two random elements: one each note, about evenly
        const std::string t = sound({{4, 1}, {4, 1}});
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        int count[4] = {};
        for (int k = 0; k < 400; ++k) ++count[played(r, 2)];
        CHECK(count[3] == 0 && count[1] > 160 && count[2] > 160 && count[0] + count[1] + count[2] == 400);
    }
    // elements past the 32nd, up to the 73rd, are chosen as the first ones are: `mode(e)` and `level(e)` for 73 elements
    auto many = [](auto mode, auto level) {
        std::string t = "oscairn-sampler-sound/0\nsample s\n";
        for (int e = 0; e < 73; ++e)
            t += "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=18 amp_level=" + std::to_string(level(e)) + " xa_control=" + std::to_string(mode(e)) + " element_number=" + std::to_string(e + 1) + "\n";
        for (int e = 0; e < 73; ++e) t += "region key=" + std::string(mode(e) || level(e) ? "0-127" : "0-0") + " root=60 element=" + std::to_string(e) + " sample=0 loop=0-4410\n";
        return t;
    };
    auto heard = [](Rig& r) { r.core->noteOn(0, 0, 0, 60, 1.0f); return std::fabs(double(r.run(256)[400])); };
    {   // a cycle of 73: only the 41st and the last are heard, on their own turns, and it starts over after the last
        const std::string t = many([](int) { return 3; }, [](int e) { return e == 40 || e == 72 ? 127 : 0; });
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        for (int k = 0; k < 2 * 73; ++k) {
            const bool want = k % 73 == 40 || k % 73 == 72, got = heard(r) > 0.01;
            if (want != got) { ++failures; std::printf("  cycle of 73, note %d: %s\n", k, got ? "heard" : "silent"); }
        }
    }
    {   // plain elements past the 32nd play, with and without a switch element that selects them
        for (int sw : {0, 6}) {
            const std::string t = many([&](int e) { return e == 70 ? sw : 0; }, [](int e) { return e == 70 ? 127 : 0; });
            Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
            CHECK((heard(r) > 0.01) == (sw == 0));
            r.core->setControl(0, 16, 1.0f);
            CHECK(heard(r) > 0.01);
        }
    }
    {   // one of 73 random elements a note, those past the 32nd among them: 41 of the 73 are heard
        const std::string t = many([](int) { return 4; }, [](int e) { return e >= 32 ? 127 : 0; });
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        int n = 0;
        double lo = 1e9, hi = 0;
        for (int k = 0; k < 400; ++k) { const double x = heard(r); if (x > 0.01) { ++n; lo = std::min(lo, x); hi = std::max(hi, x); } }
        CHECK(n > 180 && n < 270 && hi < 1.01 * lo);  // 41 / 73 of 400 is 225; one element at a time, so one level
    }
}

// Mono mode (the part's `mono`; the fork's law, measured there: K54, xa1): a note cuts the sound's other notes'
// element voices (the 6 ms off time); the newest held key starts again when the sounding note ends; legato elements
// play on a note while another key is held (a held key started again counts itself), in a group with a plain element,
// whose plain elements give way. Element 0 is plain and hard left, element 1 legato and hard right: the side that
// sounds tells which one played.
static void monoMode() {
    auto sound = [](bool mono) {
        return std::string("oscairn-sampler-sound/0\n") + (mono ? "part mono=1\n" : "") +
               "sample s\n"
               "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1\n"
               "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=127 xa_control=1\n"
               "region key=0-127 root=60 element=0 sample=0 loop=0-4410\n"
               "region key=0-127 root=60 element=1 sample=0 loop=0-4410\n";
    };
    auto peak = [](const std::vector<float>& o, size_t ch, size_t from) {
        float m = 0;
        for (size_t i = 2 * from + ch; i < o.size(); i += 2) m = std::max(m, std::fabs(o[i]));
        return m;
    };
    {   // mono: the note alone plays the plain element; a second note while the first is held plays the legato one and
        // the plain one gives way; the held key starts again when the sounding note ends, as a legato note
        Rig r(sound(true).c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        auto o = r.run(512);
        CHECK(peak(o, 0, 256) > 0.01 && peak(o, 1, 256) == 0);
        r.core->noteOn(1, 0, 0, 62, 1.0f);
        o = r.run(1024);
        CHECK(peak(o, 0, 512) == 0 && peak(o, 1, 512) > 0.01);  // the legato element plays, the plain one gives way
        CHECK(r.core->elementVoices() == 1);   // the first note's layer is cut
        CHECK(r.core->output(0).layers == 0 && r.core->output(1).layers > 0);  // the held key's slot is silent
        CHECK(r.core->voice(0).sounding);  // but still held: the slot stays on for the restart
        r.core->noteOff(1);
        o = r.run(1024);
        CHECK(r.core->output(0).layers > 0);   // the held key started again
        CHECK(peak(o, 0, 512) == 0 && peak(o, 1, 512) > 0.01);  // as a legato note
        r.core->noteOff(0);  // the sounding note ends: the held key's slot stays on, silent
        r.run(24000);
        CHECK(r.core->voiceCount() == 0 && r.core->elementVoices() == 0);  // nothing is held, nothing sounds
    }
    {   // the fork's law counts only the part's elements as a group's plain ones: a legato element in group 1 whose
        // only plain element is in group 2 never plays (the unused element slots are not plain elements)
        const std::string t = "oscairn-sampler-sound/0\npart mono=1\nsample s\n"
                              "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1 element_group=2\n"
                              "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=127 xa_control=1\n"
                              "region key=0-127 root=60 element=0 sample=0 loop=0-4410\n"
                              "region key=0-127 root=60 element=1 sample=0 loop=0-4410\n";
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(512);
        r.core->noteOn(1, 0, 0, 62, 1.0f);
        const auto o = r.run(1024);
        CHECK(peak(o, 1, 512) == 0);  // no legato element: its group has no plain element
        CHECK(peak(o, 0, 512) > 0.01);  // group 2's plain element plays the new note
    }
    {   // key-off elements are not selected at the note (the fork's law): a legato note still sounds them at its end
        const std::string t = "oscairn-sampler-sound/0\npart mono=1\nsample s\n"
                              "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1\n"
                              "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=60 amp_pan=127 xa_control=1\n"
                              "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 xa_control=2\n"
                              "region key=0-127 root=60 element=0 sample=0 loop=0-4410\n"
                              "region key=0-127 root=60 element=1 sample=0 loop=0-4410\n"
                              "region key=0-127 root=60 element=2 sample=0 loop=0-4410\n";
        Rig r(t.c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(512);
        r.core->noteOn(1, 0, 0, 62, 1.0f);  // legato
        r.run(1024);
        r.core->noteOff(0);  // the held, silent key ends first
        r.run(24000);
        const uint32_t before = r.core->elementVoices();
        r.core->noteOff(1);  // the legato note ends: its key-off element starts
        r.run(16);
        CHECK(r.core->elementVoices() == before + 1);
    }
    {   // poly: legato never plays, both notes sound the plain element
        Rig r(sound(false).c_str(), constant(4410, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        auto o = r.run(512);
        CHECK(peak(o, 0, 256) > 0.01 && peak(o, 1, 256) == 0);
        r.core->noteOn(1, 0, 0, 62, 1.0f);
        o = r.run(512);
        CHECK(peak(o, 0, 256) > 0.01 && peak(o, 1, 256) == 0);
        CHECK(r.core->elementVoices() == 2);
        r.core->noteOff(0); r.core->noteOff(1);
        r.run(4410);
        CHECK(r.core->voiceCount() == 0);
    }
}

// Key-on delay (the fork's K52 knots): the element starts that many frames after note-on, on its own frame whatever the
// blocks; a note that ends before the delay leaves no voice and ends its slot.
static void keyOnDelay() {
    const int64_t want = std::llround(laws::keyOnDelaySeconds(40) * 44100);  // 1.4259 s
    NEAR(laws::keyOnDelaySeconds(40), 1.4259, 1e-9);
    NEAR(laws::keyOnDelaySeconds(36), (1.0226 + 1.4259) / 2, 1e-9);
    for (int block : {128, 37}) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 keyon_delay=40", constant(4410, 16384), 1, 44100.f, "0-4410", 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        CHECK(r.core->voiceCount() == 1 && r.core->elementVoices() == 0);
        const auto o = r.run(70000, block);
        int64_t first = -1;
        for (size_t i = 0; i < o.size() / 2; ++i) if (o[2 * i] != 0) { first = int64_t(i); break; }
        CHECK(first == want);
    }
    Rig c("ampeg_attack=0 keyon_delay=40", constant(4410, 16384), 1, 44100.f, "0-4410", 44100);
    c.core->noteOn(0, 0, 0, 60, 1.0f);
    c.run(22050);
    c.core->noteOff(0);  // before the delay: nothing starts, the slot ends
    CHECK(c.core->voiceCount() == 0);
    const auto o = c.run(88200);
    double peak = 0;
    for (float x : o) peak = std::max(peak, double(std::fabs(x)));
    CHECK(peak == 0 && c.core->elementVoices() == 0);
    c.core->noteOn(1, 0, 0, 60, 1.0f);
    c.core->choke(1, 64);  // a choke drops the held-back layer too
    CHECK(c.core->voiceCount() == 0);
}

// The part's cutoff and resonance offsets (measured): 8 index steps and 2 resonance steps a unit on every element, within
// the limits.
static void partOffsets() {
    Rig r("oscairn-sampler-sound/0\npart part_cutoff=16 part_resonance=-8 part_feg_depth=-8\nsample s\nelement fil_type=0 fil_cutoff=400 fil_resonance=40 fileg_depth=32\n"
          "element fil_type=0 fil_cutoff=1000 fil_resonance=10 fileg_depth=-60\nregion element=0 sample=0\nregion element=1 sample=0\n", constant(4410, 16384), 44100.f, 44100);
    CHECK(r.sound->element[0].v[FilCutoff] == 528 && r.sound->element[0].v[FilResonance] == 24);
    CHECK(r.sound->element[1].v[FilCutoff] == 1023 && r.sound->element[1].v[FilResonance] == 0);
    CHECK(r.sound->element[0].v[FilEgDepth] == 16 && r.sound->element[1].v[FilEgDepth] == -64);
}

// Resonance velocity sensitivity (measured): the law's values, and the voice's damping at a soft note.
static void resonanceVelocity() {
    CHECK(laws::resonanceAtVelocity(64, 63, 127) == 64 && laws::resonanceAtVelocity(64, 63, 64) == 32 && laws::resonanceAtVelocity(64, 63, 1) == 0);
    CHECK(laws::resonanceAtVelocity(127, -64, 64) == 95 && laws::resonanceAtVelocity(64, -16, 127) == 48 && laws::resonanceAtVelocity(40, 0, 1) == 40);
    // a step through type 0 at resonance 100: the softest note with sensitivity +63 rings as resonance 36
    auto ring = [](const std::string& el, float vel) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=500 fil_keyfollow=64 fileg_depth=0 " + el, constant(4410, 16384), 1, 44100.f, nullptr, 44100);
        r.core->noteOn(0, 0, 0, 60, vel);
        const auto o = r.run(4096);
        double peak = 0;
        for (size_t i = 0; i < o.size(); i += 2) peak = std::max(peak, double(o[i]));
        return peak;
    };
    NEAR(ring("fil_resonance=100 fil_res_velsens=63", 1.0f / 127), ring("fil_resonance=36", 1.0f / 127), 1e-6);
    CHECK(ring("fil_resonance=100 fil_res_velsens=63", 1.0f) > 1.2 * ring("fil_resonance=0", 1.0f));
}

// Pitch velocity sensitivity (measured): +63 at velocity 64 is 600 cents up, -32 at 127 595.3 down.
static void pitchVelocity() {
    struct { int s; float vel; double cents; } cases[] = {{63, 64 / 127.f, 600.0}, {-32, 1.0f, -127 * 32 * 1200.0 / 8192}, {16, 100 / 127.f, 100 * 16 * 1200.0 / 8192}};
    for (auto& c : cases) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_velsens=" + std::to_string(c.s), sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        r.core->noteOn(0, 0, 0, 60, c.vel);
        NEAR(sineCents(r.run(22050), 4410, 22050, 441, 44100), c.cents, 0.6);
    }
}

// Random pitch depth (measured): depth 16 draws whole steps of 18.75 cents within +-3, each about as often.
static void randomPitch() {
    Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_random=16", sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
    int count[7] = {}, off = 0;
    for (int n = 0; n < 140; ++n) {
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const double c = sineCents(r.run(8192), 1000, 8192, 441, 44100), k = c / 18.75;
        if (std::fabs(k - std::round(k)) > 0.05 || std::fabs(k) > 3.05) ++off; else ++count[int(std::lround(k)) + 3];
    }
    CHECK(off == 0);
    for (int k = 0; k < 7; ++k) CHECK(count[k] >= 8);
}

// Key assign Single's re-struck key: the shell calls Core::chokeRelease on the sound's earlier note on the key. The
// old note falls on a straight line in dB at 25 ms per 60 dB (2.4 dB a ms) from the level it stands at, whatever the
// element's release time and whether it is held, released or held by the pedal (measured:
// data/measurements/single-retrigger-2026-12-04/README.md). The core has no key assign, so the test starts both notes
// and calls the method the shell calls for the earlier one.
static void singleRetrigger() {
    const long hold = 4800;  // the old note's steady level; released, 1000 frames into its release
    for (double sr : {44100.0, 48000.0, 96000.0}) {
        for (int mode = 0; mode < 3; ++mode) {  // 0 held, 1 released, 2 held by the pedal
            // release 0 is this engine's instant release (the fork's law), so nothing is left to fade; 50 and 127 are
            // the released cases (the reference's r0/r127 takes differ from its release 96 not at all)
            const std::vector<int> releases = mode == 1 ? std::vector<int>{50, 127} : std::vector<int>{50};
            for (int release : releases) {
                Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=" + std::to_string(release),
                      constant(44100, 16384), 1, 44100.f, nullptr, sr);
                r.core->noteOn(0, 0, 0, 60, 1.0f);
                r.run(hold, 16);
                if (mode == 1) { r.core->noteOff(0); r.run(1000, 16); }
                if (mode == 2) { r.core->setSustain(0, 1.0f); r.core->keyUp(0); r.run(1000, 16); }
                const double at0 = r.core->voice(0).level > 0 ? 20.0 * std::log10(r.core->voice(0).level) : 0.0;
                r.core->noteOn(1, 0, 0, 60, 1.0f);  // the new note on the key
                r.core->chokeRelease(0);              // what the shell does to the earlier note
                long done = 0;
                for (long target : {long(0.010 * sr), long(0.020 * sr)}) {
                    while (done + 16 <= target) { r.run(16, 16); done += 16; }  // control steps, so the level is exact
                    const double level = r.core->voice(0).level;
                    const double db = level > 0 ? 20.0 * std::log10(level) - at0 : -1e9;
                    const double want = -60.0 * double(done) / (laws::kSingleRetriggerSecondsPer60dB * sr);
                    if (!(std::fabs(db - want) <= 2.0)) {
                        ++failures;
                        std::printf("  sr %.0f mode %d release %d: %.3f s old note %.2f dB, want %.2f\n", sr, mode, release, double(done) / sr, db, want);
                    }
                    // a note-off or the pedal coming up during the fade does not bring the note's own release back
                    if (mode == 0) r.core->noteOff(0);
                    if (mode == 2) { r.core->setSustain(0, 0.0f); r.core->noteOff(0); }
                }
                r.run(long(0.040 * sr), 16);  // past the line's end (96 dB at 25 ms per 60 dB): only the new note sounds
                CHECK(r.core->elementVoices() == 1);
            }
        }
    }
}

// Random pan depth (the reference's law, docs/acceptance.md (u)): whole raw pan steps from the depth's distribution, the
// draw a byte of the reference's 8-bit generator (two steps an element voice, the first the draw), added to the element's
// pan and the key bank's before the balance law.
static void randomPan() {
    // the distributions: over the 256 bytes symmetric, every depth from 1 up spreading, the widest +-63
    for (int depth : {1, 2, 16, 64, 127}) {
        int count[129] = {};
        for (int b = 0; b < 256; ++b) ++count[64 + laws::randomPanSteps(depth, uint8_t(b))];
        for (int k = 1; k <= 64; ++k) CHECK(count[64 + k] == count[64 - k]);
        int w = 64;
        while (!count[64 + w]) --w;
        CHECK(w == (depth == 1 || depth == 2 ? 1 : depth == 16 ? 11 : depth == 64 ? 37 : 63));
        if (depth == 1) CHECK(count[64] == 196);  // 60 of 256 draws move one step
    }
    CHECK(laws::randomPanSteps(0, 200) == 0);
    // the generator: from 0 it visits 128 states; the first draws 17, 173, 169; and its first 64 element voices at depth
    // 127 go 51 left and 12 right (the reference leans left for this reason; measured 63 % with its LFOs drawing too)
    {
        uint8_t x = 0;
        bool seen[256] = {};
        int states = 0;
        for (int i = 0; i < 256; ++i) { states += !seen[x]; seen[x] = true; x = laws::panDrawStep(x); }
        CHECK(states == 128);
        x = 0;
        int draws[3], left = 0, right = 0;
        for (int i = 0; i < 64; ++i) {
            const uint8_t b = x = laws::panDrawStep(x);
            x = laws::panDrawStep(x);
            if (i < 3) draws[i] = b;
            const int o = laws::randomPanSteps(127, b);
            left += o < 0; right += o > 0;
        }
        CHECK(draws[0] == 17 && draws[1] == 173 && draws[2] == 169);
        CHECK(left == 51 && right == 12);
    }
    // through the engine at element pan 20, where a raw step is a level step (the balance law's grid is 0.375 dB, so
    // steps at the centre would be inaudible): depth 0 every note at the element's pan, depth 16 over the generator's
    // 64-voice cycle from 10 to 29 (draws -10..+9)
    auto panRatio = [](int pan) {
        auto far = [](int distance) {
            const double s = std::sin(1.5707963267948966 * distance / 64.0);
            return s <= 0.0 ? 0.0 : std::pow(10.0, -0.375 * std::round(-40.0 * std::log10(s) / 0.375) / 20.0);
        };
        return pan < 64 ? 1.0 / far(pan - 1) : pan > 64 ? far(127 - pan) : 1.0;
    };
    auto panOf = [&](double q) {
        int best = 64;
        double bd = 1e9;
        for (int p = 1; p <= 127; ++p) {
            const double d = std::fabs(std::log(q) - std::log(panRatio(p)));
            if (d < bd - 1e-9) { bd = d; best = p; }
        }
        return best;
    };
    for (int depth : {0, 16}) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 pan_random=" + std::to_string(depth) + " amp_pan=20",
              sine(44100, 441, 44100, 16384), 1, 44100.f, "0-44100", 44100);
        int lo = 127, hi = 0;
        for (int i = 0; i < 256; ++i) {
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(256);
            double l = 0, rr = 0;
            for (int j = 0; j < 256; ++j) { l += double(o[size_t(2 * j)]) * o[size_t(2 * j)]; rr += double(o[size_t(2 * j + 1)]) * o[size_t(2 * j + 1)]; }
            r.core->noteOff(0);
            r.run(64);
            const int p = panOf(std::sqrt(l / rr));
            lo = std::min(lo, p); hi = std::max(hi, p);
        }
        if (depth) CHECK(lo == 10 && hi == 29);
        else CHECK(lo == 20 && hi == 20);
    }
}

// Alternate pan depth (measured on the reference, docs/acceptance.md (v)): the sound's side flips at every note-on (a
// note-off does not flip it), the parameter's sign the first note after the sound is installed or reset, in raw pan steps
// added to the element pan and the key bank pan before the one clamp and the balance law; +63 moves 64 steps; the
// key-off elements take the sound's own key-off side, flipped at each note's key-off start.
static void alternatePan() {
    struct LR { float l, r; };
    auto gains = [](int pan) { LR g{1.0f, 1.0f}; laws::balanceGains(pan, g.l, g.r); return g; };
    // 16 steps right, then left, then right; and the mirror with -16 (left first)
    for (int depth : {16, -16}) {
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=" + std::to_string(depth), constant(30000, 16384), 1, 44100.f, nullptr, 44100);
        for (int note = 0; note < 3; ++note) {
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(4800);
            const LR g = gains(64 + (note % 2 ? -depth : depth));
            NEAR(o[2 * 4000], 16384 * kUnit * g.l, 1e-7);
            NEAR(o[2 * 4000 + 1], 16384 * kUnit * g.r, 1e-7);
        }
    }
    // the default (0) leaves the sound as it was, bit for bit
    std::vector<float> plain, alt;
    for (int k = 0; k < 2; ++k) {
        const std::string el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127" + (k ? " pan_alternate=0" : std::string());
        Rig r(el, constant(30000, 16384), 1, 44100.f, nullptr, 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        if (k) alt = r.run(4800); else plain = r.run(4800);
    }
    CHECK(plain == alt);
    {   // the sound's direction is shared: element 0 +-16 and element 1 -+32 take their own sign on the same note
        const char* text = "oscairn-sampler-sound/0\nsample s\n"
                           "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16\n"
                           "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=-32\n"
                           "region key=0-127 root=60 element=0 sample=0 loop=100-29000\n"
                           "region key=0-127 root=60 element=1 sample=0 loop=100-29000\n";
        Rig r(text, constant(30000, 16384), 44100.f, 44100);
        for (int note = 0; note < 3; ++note) {
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(4800);
            const LR a = gains(note % 2 ? 48 : 80), b = gains(note % 2 ? 96 : 32);
            NEAR(o[2 * 4000], 16384 * kUnit * (a.l + b.l), 1e-7);
            NEAR(o[2 * 4000 + 1], 16384 * kUnit * (a.r + b.r), 1e-7);
        }
    }
    {   // a held-back layer keeps the side its note took (the direction is read at the note, not at the start)
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16 keyon_delay=4", constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(4800);
        const LR g = gains(80);
        NEAR(o[2 * 4000], 16384 * kUnit * g.l, 1e-7);
        NEAR(o[2 * 4000 + 1], 16384 * kUnit * g.r, 1e-7);
    }
    {   // a note-off between note-ons does not flip the side: right, then left with the first note's off between
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 pan_alternate=16", constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        for (int note = 0; note < 3; ++note) {
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(4800);
            const LR g = gains(note % 2 ? 48 : 80);
            NEAR(o[2 * 4000], 16384 * kUnit * g.l, 1e-7);
            NEAR(o[2 * 4000 + 1], 16384 * kUnit * g.r, 1e-7);
            r.core->noteOff(0);
            r.run(4800);
        }
    }
    {   // +63 moves 64 steps: element pan 32 to 96, then 32 - 64 clamped to 1 (measured A_p32_dp63)
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan=32 pan_alternate=63", constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        for (int pan : {96, 1}) {
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(4800);
            const LR g = gains(pan);
            NEAR(o[2 * 4000], 16384 * kUnit * g.l, 1e-7);
            NEAR(o[2 * 4000 + 1], 16384 * kUnit * g.r, 1e-7);
        }
    }
    {   // key-off elements: their own side, not their note's (measured D_p64_dp32_keyoff_nested): notes A then B, B's
        // key-off sound first takes the parameter's side (right), A's then the other (left), though A's note was right
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16 xa_control=2", constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.core->noteOn(1, 0, 0, 62, 1.0f);
        r.core->noteOff(1);
        auto o = r.run(4800);
        const LR b = gains(80), a = gains(48);
        NEAR(o[2 * 4000], 16384 * kUnit * b.l, 1e-7);
        NEAR(o[2 * 4000 + 1], 16384 * kUnit * b.r, 1e-7);
        r.core->noteOff(0);
        o = r.run(4800);
        NEAR(o[2 * 4000], 16384 * kUnit * (a.l + b.l), 1e-7);
        NEAR(o[2 * 4000 + 1], 16384 * kUnit * (a.r + b.r), 1e-7);
    }
    {   // the element pan and the alternate steps add before the clamp: hard right stays silent on the left
        Rig r("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan=127 pan_alternate=16", constant(30000, 16384), 1, 44100.f, "100-29000", 44100);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(4800);
        const LR g = gains(127);
        NEAR(o[2 * 4000], 16384 * kUnit * g.l, 1e-7);
        NEAR(o[2 * 4000 + 1], 16384 * kUnit * g.r, 1e-7);
    }
    {   // the coverage report: the depth is played, so no value of it is reported
        std::unique_ptr<SoundData> d(new SoundData);
        char err[256];
        CHECK(readText("oscairn-sampler-sound/0\nsample s\nelement pan_alternate=16\nregion element=0 sample=0\n", *d, err, sizeof err));
        Gap g[16];
        CHECK(notCovered(*d, g, 16) == 0);
    }
}

// Portamento (measured, docs/acceptance.md (w)): the rate index of a time and time mode, the rate of an index, and the glide
// through the core: from the last note's key in a straight line in cents, a step each tick of the glide clock; time 0 none;
// fingered only while another key is down; rate 2 starts at most an octave away; time 1 takes an octave's time.
static void portamento() {
    CHECK(laws::portamentoIndex(2, 0, 1200) == 118 && laws::portamentoIndex(5, 0, 1200) == 118 && laws::portamentoIndex(64, 0, 2400) == 81);
    CHECK(laws::portamentoIndex(64, 1, 1200) == 81 && laws::portamentoIndex(64, 1, 2400) == 96 && laws::portamentoIndex(16, 1, -2400) == 120);
    CHECK(laws::portamentoIndex(100, 1, 200) == 7 && laws::portamentoIndex(100, 3, 1200) == 32);
    // measured (cents a second): time 64 3664, time 127 12.13, time 1 42988
    NEAR(laws::portamentoCentsPerSecond(81), 3664.5, 3664.5 * 0.002);
    NEAR(laws::portamentoCentsPerSecond(0), 12.13, 12.13 * 0.04);
    NEAR(laws::portamentoCentsPerSecond(119), 42988, 42988 * 0.002);
    // a 441 Hz sine at root 60; the pitch (cents from key 60) over a window of the output, from its rising zero crossings
    auto cents = [](const std::vector<float>& o, double a, double b) {
        double first = -1, last = -1; int n = 0;
        for (size_t i = size_t(a * 44100) + 1; i < size_t(b * 44100) && i < o.size() / 2; ++i)
            if (o[2 * i - 2] < 0 && o[2 * i] >= 0) { const double t = double(i) - 1 + o[2 * i - 2] / (o[2 * i - 2] - o[2 * i]); if (first < 0) first = t; last = t; ++n; }
        return n < 2 ? -9999.0 : 1200 * std::log2(44100.0 * (n - 1) / (last - first) / 441.0);
    };
    // two notes 0.2 s apart (the first released at the second unless `legato`); the second note's output
    auto play = [](const char* part, int second, bool legato) {
        const std::string text = std::string("oscairn-sampler-sound/0\npart ") + part + "\nsample s\n"
            "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
        Rig r(text.c_str(), sine(44100, 441, 44100, 16384), 44100.f, 44100);
        r.core->setGain(0, 1, 0);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(8820);
        if (!legato) r.core->noteOff(0);
        r.core->noteOn(1, 0, 0, second, 1.0f);
        return r.run(44100);
    };
    {   // time 64, an octave up: 36.56 cents a tick (9.977 ms) from 1200 below; there by 0.33 s
        const auto o = play("portamento=64", 72, false);
        for (double t : {0.05, 0.1, 0.15, 0.2, 0.25}) NEAR(cents(o, t - 0.005, t + 0.005), 3664.5 * t, 45.0);
        NEAR(cents(o, 0.4, 0.5), 1200.0, 1.0);
    }
    {   // the same down two octaves: twice as long
        const auto o = play("portamento=64", 36, false);
        NEAR(cents(o, 0.45, 0.47), -2400.0 + 2400.0 - 3664.5 * 0.46, 45.0);
        NEAR(cents(o, 0.8, 0.9), -2400.0, 1.0);
    }
    NEAR(cents(play("portamento=0", 72, false), 0.01, 0.05), 1200.0, 1.0);                          // time 0: none
    NEAR(cents(play("portamento=64 portamento_mode=0", 72, false), 0.01, 0.05), 1200.0, 1.0);       // fingered, re-struck: none
    NEAR(cents(play("mono=1 portamento=64 portamento_mode=0", 72, true), 0.095, 0.105), 366.0, 45.0);  // fingered, legato (mono): glides
    NEAR(cents(play("portamento=64 portamento_time_mode=2", 84, false), 0.095, 0.105), 1566.0, 45.0);  // rate 2: from an octave below
    NEAR(cents(play("portamento=64 portamento_time_mode=1", 84, false), 0.095, 0.105), 720.0, 75.0);   // time 1: index 96, about twice as fast
    NEAR(cents(play("portamento=64 portamento_time_mode=1", 84, false), 0.4, 0.5), 2400.0, 1.0);
}

// Streamed voices play exactly as the same audio in memory: one-shots, transposed up two octaves and more,
// over blocks split by events; a voice whose stream comes too late is shed with a short fade, counted, and ends.
static void streaming() {
    std::vector<int16_t> tone(30000);
    uint32_t r = 7;
    for (size_t i = 0; i < tone.size(); ++i) { r = r * 1664525u + 1013904223u; tone[i] = int16_t(9000 * std::sin(0.031 * double(i)) + float(int32_t(r) >> 20)); }
    for (int key : {60, 84, 103}) {
        Rig a("ampeg_decay1=127 ampeg_decay2=127", tone, 1, 44100.f, nullptr), b("ampeg_decay1=127 ampeg_decay2=127", tone, 1, 44100.f, nullptr);
        b.stream(4096);
        a.core->noteOn(0, 0, 0, key, 0.8f); b.core->noteOn(0, 0, 0, key, 0.8f);
        const auto x = a.run(40000, 128, {37, 90}), y = b.run(40000, 128, {37, 90});
        CHECK(x == y);
        CHECK(!b.core->voice(0).sounding && b.core->streamSheds() == 0);  // the one-shot ended
    }
    // late: 300 frames a block reach the stream, the voice at key 84 (3.7 frames an output frame) needs more
    Rig c("ampeg_decay1=127 ampeg_decay2=127", tone, 1, 44100.f, nullptr);
    c.stream(4096, 300);
    c.core->noteOn(0, 0, 0, 84, 0.8f);
    const auto z = c.run(4000);
    CHECK(c.core->streamSheds() == 1u);
    CHECK(!c.core->voice(0).sounding);
    float worst = 0;  // no click: the last frames fall to zero within a fade
    for (size_t i = 2; i + 1 < z.size(); i += 2) worst = std::max(worst, std::fabs(z[i] - z[i - 2]));
    CHECK(worst < 0.05f);
}

// The counts of refused notes and layers (Core::skippedNotes): a note with no slot, a layer whose plan's
// pool is full, a region past a note's layer limit. The counter never moves on a sound that fits.
static void skippedNotes() {
    auto times = [](const char* line, int n) { std::string s; for (int i = 0; i < n; ++i) s += line; return s; };
    const std::string head = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n";
    const std::string region = "region key=0-127 root=60 element=0 sample=0\n";
    // regions a note that overfill the pool: kPoolVoices / kMaxVoices layers a note fit exactly, one more
    // overfills it (kPoolVoices is a multiple of kMaxVoices)
    const uint32_t fit = kPoolVoices / kMaxVoices, over = fit + 1;
    const std::string fits = head + times(region.c_str(), fit);
    const std::string overfills = head + times(region.c_str(), over);
    for (double sr : {44100.0, 48000.0, 96000.0}) {
        Rig r(overfills.c_str(), constant(int(sr), 16384), 48000.f, sr);
        CHECK(r.core->skippedNotes() == 0);
        for (uint32_t v = 0; v < kMaxVoices; ++v) r.core->noteOn(v, 0, 0, 60, 1.0f);
        CHECK(r.core->elementVoices() == kPoolVoices);  // the pool is full
        CHECK(r.core->skippedNotes() == kMaxVoices * over - kPoolVoices);  // and what did not fit is counted
        const uint32_t n = r.core->skippedNotes();
        r.core->noteOn(kMaxVoices, 0, 0, 60, 1.0f);  // no slot: a note refused
        CHECK(r.core->skippedNotes() == n + 1);
        r.core->noteOff(0);  // the note-off path changes nothing
        CHECK(r.core->skippedNotes() == n + 1);
    }
    // fit regions a note: 64 notes of fit layers fill the pool exactly, nothing is refused
    Rig q(fits.c_str(), constant(48000, 16384), 48000.f, 48000);
    for (uint32_t v = 0; v < kMaxVoices; ++v) q.core->noteOn(v, 0, 0, 60, 1.0f);
    CHECK(q.core->elementVoices() == kPoolVoices);
    CHECK(q.core->skippedNotes() == 0);
    // 17 regions over every key: a note starts 16 (kMaxLayers) and the 17th is counted
    const std::string many = head + times(region.c_str(), kMaxLayers + 1);
    Rig m(many.c_str(), constant(48000, 16384), 48000.f, 48000);
    m.core->noteOn(0, 0, 0, 60, 1.0f);
    CHECK(m.core->elementVoices() == kMaxLayers);
    CHECK(m.core->skippedNotes() == 1);
}

// Drum kits (sound format v1, docs/sound-format.md "Drum kits"): a kit is a version 1 sound with the part parameter
// drum_kit=1, its elements one per key (key_lo = key_hi = the key, 24-96, at most 73), each playing its regions or
// waveform as any element; the per-key parameters no element parameter expressed (receive_note_off, alternate_group, key_output); playback is not
// built, so compile() refuses it. The test finds the parameters by their text ids and uses the reference's 73 keys, so
// it also runs against an engine without the form (and fails there).
static void drumKit() {
    std::unique_ptr<SoundData> a(new SoundData), b(new SoundData), x(new SoundData);
    char err[256] = {};
    const int kit = findPartParam("drum_kit", 8), rno = findParam("receive_note_off", 16), ag = findParam("alternate_group", 15), ko = findParam("key_output", 10);
    CHECK(kit >= 0 && rno >= 0 && ag >= 0 && ko >= 0);
    if (kit < 0 || rno < 0 || ag < 0 || ko < 0) return;
    // 73 keys (C0..C6, 24-96), one element a key, each with its own level; the first carries the new parameters and
    // plays a region, the others a shared waveform
    const std::string wave = "waveform " + std::string(64, 'a') + "\n";
    std::string text = "oscairn-sampler-sound/1\npart drum_kit=1\nsample sample:" + std::string(64, 'b') + "\n" + wave;
    for (int k = 24; k <= 96; ++k) {
        text += "element key_lo=" + std::to_string(k) + " key_hi=" + std::to_string(k) + " amp_level=" + std::to_string(127 - k);
        text += k == 24 ? " receive_note_off=1 alternate_group=127 key_output=95" : " waveform=1";
        text += "\n";
    }
    text += "region key=24-24 vel=1-127 root=24 element=0 sample=0\n";
    CHECK(readText(text.c_str(), *a, err, sizeof err));
    if (!readText(text.c_str(), *a, err, sizeof err)) { std::printf("  kit text: %s\n", err); return; }
    CHECK(a->elements == 73 && a->part[kit] == 1 && a->element[0].v[rno] == 1 && a->element[0].v[ag] == 127 && a->element[0].v[ko] == 95);
    CHECK(a->element[72].v[KeyLo] == 96 && a->element[72].v[KeyHi] == 96 && a->element[72].v[AmpLevel] == 31 && a->regions == 1);
    // blob and text round trips
    std::vector<uint8_t> blob(writeBlob(*a, nullptr, 0));
    writeBlob(*a, blob.data(), blob.size());
    CHECK(blob[4] == 1 && readBlob(blob.data(), blob.size(), *b, err, sizeof err) && *a == *b);
    std::vector<char> t(writeText(*a, nullptr, 0) + 1);
    writeText(*a, t.data(), t.size());
    CHECK(readText(t.data(), *b, err, sizeof err) && *a == *b);
    // every single-byte corruption and every truncation of the kit blob is refused
    int accepted = 0;
    for (size_t i = 0; i < blob.size(); ++i) { std::vector<uint8_t> y = blob; y[i] ^= 0x41; accepted += readBlob(y.data(), y.size(), *x, err, sizeof err); }
    for (size_t n = 0; n < blob.size(); ++n) accepted += readBlob(blob.data(), n, *x, err, sizeof err);
    CHECK(accepted == 0);
    // a sound that is not a kit is unchanged: 32 elements, drum_kit 0, read back equal
    std::string plain = "oscairn-sampler-sound/1\nwaveform " + std::string(64, 'a') + "\n";
    for (int k = 0; k < 32; ++k) plain += "element waveform=1\n";
    CHECK(readText(plain.c_str(), *b, err, sizeof err) && b->elements == 32 && b->part[kit] == 0);
    std::vector<uint8_t> pb(writeBlob(*b, nullptr, 0));
    writeBlob(*b, pb.data(), pb.size());
    CHECK(readBlob(pb.data(), pb.size(), *x, err, sizeof err) && *b == *x);
    // and so is one of 73 elements on 73 waveforms, through the blob and the text
    {
        std::string all = "oscairn-sampler-sound/1\n";
        for (int k = 0; k < 73; ++k) { char hex[65]; std::snprintf(hex, sizeof hex, "%064x", k + 1); all += std::string("waveform ") + hex + "\n"; }
        for (int k = 0; k < 73; ++k) all += "element element_number=" + std::to_string(k == 72 ? 128 : k + 1) + " waveform=" + std::to_string(k + 1) + "\n";
        CHECK(readText(all.c_str(), *b, err, sizeof err) && b->elements == 73 && b->waveforms == 73 && b->part[kit] == 0 && b->element[72].v[ElementNumber] == 128);
        std::vector<uint8_t> ab(writeBlob(*b, nullptr, 0));
        writeBlob(*b, ab.data(), ab.size());
        CHECK(readBlob(ab.data(), ab.size(), *x, err, sizeof err) && *b == *x);
        std::vector<char> at(writeText(*b, nullptr, 0) + 1);
        writeText(*b, at.data(), at.size());
        CHECK(readText(at.data(), *x, err, sizeof err) && *b == *x);
    }
    // the minimum kit (one key) and the new parameters at their maxima round trip
    CHECK(readText(("oscairn-sampler-sound/1\npart drum_kit=1\n" + wave + "element key_lo=24 key_hi=24 waveform=1 receive_note_off=1 alternate_group=127 key_output=95\n").c_str(), *b, err, sizeof err));
    CHECK(b->elements == 1 && b->part[kit] == 1 && b->element[0].v[rno] == 1 && b->element[0].v[ag] == 127 && b->element[0].v[ko] == 95);
    std::vector<uint8_t> mb(writeBlob(*b, nullptr, 0));
    writeBlob(*b, mb.data(), mb.size());
    CHECK(readBlob(mb.data(), mb.size(), *x, err, sizeof err) && *b == *x);
    std::vector<char> mt(writeText(*b, nullptr, 0) + 1);
    writeText(*b, mt.data(), mt.size());
    CHECK(readText(mt.data(), *x, err, sizeof err) && *b == *x);
    // the refusals, each with the reason it names
    auto refused = [&](const std::string& s, const char* why) {
        CHECK(!readText(s.c_str(), *x, err, sizeof err));
        if (!std::strstr(err, why)) { ++failures; std::printf("  error '%s' lacks '%s'\n", err, why); }
    };
    const std::string kitHead = "oscairn-sampler-sound/1\npart drum_kit=1\n" + wave, key = " waveform=1\n";
    refused("oscairn-sampler-sound/1\npart drum_kit=2\n" + wave + "element key_lo=24 key_hi=24" + key, "bad value");
    refused("oscairn-sampler-sound/0\npart drum_kit=1\nsample a.wav\nelement key_lo=24 key_hi=24\nregion key=24-24 vel=1-127 root=24 element=0 sample=0\n", "version 1");
    refused("oscairn-sampler-sound/1\npart drum_kit=1\n", "needs an element");
    refused(kitHead + "element key_lo=24 key_hi=25" + key, "not one key");
    refused(kitHead + "element key_lo=23 key_hi=23" + key, "outside");
    refused(kitHead + "element key_lo=97 key_hi=97" + key, "outside");
    refused(kitHead + "element key_lo=24 key_hi=24" + key + "element key_lo=24 key_hi=24" + key, "two elements on one key");
    refused(kitHead + "element key_lo=24 key_hi=24\n", "needs a region or an element with a waveform");  // a kit is checked as every sound
    refused(kitHead + "element key_lo=24 key_hi=24 waveform=2\n", "does not list");
    refused(kitHead + "element key_lo=24 key_hi=24 receive_note_off=2" + key, "bad value");
    refused(kitHead + "element key_lo=24 key_hi=24 alternate_group=128" + key, "bad value");
    refused(kitHead + "element key_lo=24 key_hi=24 key_output=96" + key, "bad value");
    refused(kitHead + "element key_lo=24 key_hi=24 key_assign=2" + key, "bad value");
    // 73 distinct waveforms are accepted in a drum kit; 74 waveforms are refused in any sound
    {
        std::string w73 = "oscairn-sampler-sound/1\npart drum_kit=1\n";
        for (int k = 0; k < 73; ++k) {
            char hex[65]; std::snprintf(hex, sizeof hex, "%064x", k + 1);
            w73 += std::string("waveform ") + hex + "\n";
        }
        for (int k = 0; k < 73; ++k)
            w73 += "element key_lo=" + std::to_string(24 + k) + " key_hi=" + std::to_string(24 + k) +
                   " waveform=" + std::to_string(k + 1) + (k == 0 ? " key_assign=0" : "") + "\n";
        std::unique_ptr<SoundData> k73(new SoundData), k73b(new SoundData);
        CHECK(readText(w73.c_str(), *k73, err, sizeof err) && k73->waveforms == 73 && k73->elements == 73 && k73->element[0].v[KeyAssign] == 0 && k73->element[1].v[KeyAssign] == 1);
        std::vector<uint8_t> kblob(writeBlob(*k73, nullptr, 0));
        writeBlob(*k73, kblob.data(), kblob.size());
        CHECK(readBlob(kblob.data(), kblob.size(), *k73b, err, sizeof err) && *k73 == *k73b);
        std::string w74 = "oscairn-sampler-sound/1\n";
        for (int k = 0; k < 74; ++k) {
            char hex[65]; std::snprintf(hex, sizeof hex, "%064x", k + 1);
            w74 += std::string("waveform ") + hex + "\n";
        }
        w74 += "element waveform=1\n";
        refused(w74, "too many waveforms");
    }
    std::string many = wave;
    for (int k = 0; k < 74; ++k) many += "element waveform=1\n";
    refused("oscairn-sampler-sound/1\n" + many, "too many elements");
    std::string kit74 = "oscairn-sampler-sound/1\npart drum_kit=1\n" + wave;
    for (int k = 24; k < 24 + 74; ++k) kit74 += "element key_lo=" + std::to_string(k) + " key_hi=" + std::to_string(k) + key;
    refused(kit74, "too many elements");
    // compile() accepts a kit with a waveform once its regions are expanded (0 regions before expand compiles empty),
    // and a sound with more than 73 elements is still refused
    std::unique_ptr<Compiled> c(new Compiled);
    std::unique_ptr<SoundData> over(new SoundData);
    over->elements = 74;
    CHECK(!compile(*over, nullptr, *c, err, sizeof err) && std::strstr(err, "74 elements"));
    if (!std::strstr(err, "74 elements")) std::printf("  compile: %s\n", err);
}

// docs/sound-parameters.md agrees with the parameter tables: every kParamDefs and kPartParamDefs entry
// has a row in the right table at the right position with the same index, id, lo, hi and default; each
// table has exactly kParamCount / kPartParamCount rows and no other row. The meaning column is not checked.
static void soundParametersDoc() {
    FILE* f = std::fopen(PCM_SOURCE_DIR "/docs/sound-parameters.md", "rb");
    CHECK(f != nullptr);
    if (!f) return;
    std::string doc;
    char buf[4096];
    for (size_t k; (k = std::fread(buf, 1, sizeof buf, f)) > 0;) doc.append(buf, k);
    std::fclose(f);
    struct Row { long index; std::string id; long lo, hi, def; };
    std::vector<Row> elementRows, partRows;
    std::vector<Row>* table = nullptr;
    auto trim = [](std::string s) {
        size_t a = s.find_first_not_of(" \t");
        size_t b = s.find_last_not_of(" \t");
        return a == std::string::npos ? std::string() : s.substr(a, b - a + 1);
    };
    size_t at = 0;
    while (at < doc.size()) {
        size_t end = doc.find('\n', at);
        if (end == std::string::npos) end = doc.size();
        std::string line = doc.substr(at, end - at);
        at = end + 1;
        if (!line.empty() && line.back() == '\r') line.pop_back();  // a CRLF checkout (Windows)
        if (line.rfind("## ", 0) == 0) {
            const std::string h = line.substr(3);
            table = h == "Element parameters" ? &elementRows : h == "Part parameters" ? &partRows : nullptr;
            continue;
        }
        if (!table || line.rfind("| ", 0) != 0) continue;
        // cells: | index | id | range | default | meaning | (cells[0] is empty, the line starts with '|')
        std::vector<std::string> cells;
        for (size_t p = 0;;) {
            const size_t q = line.find('|', p);
            cells.push_back(line.substr(p, q == std::string::npos ? std::string::npos : q - p));
            if (q == std::string::npos) break;
            p = q + 1;
        }
        if (cells.size() < 6) continue;
        const std::string idx = trim(cells[1]);
        if (idx == "index") continue;                              // the header row
        if (idx.find_first_not_of('-') == std::string::npos) continue;  // the separator row
        char* e = nullptr;
        const long index = std::strtol(idx.c_str(), &e, 10);
        if (e == idx.c_str() || *e != 0) continue;                 // not a number: not a row
        std::string id;
        for (const char c : cells[2]) if (c != '`') id.push_back(c);
        id = trim(id);
        const std::string range = trim(cells[3]);
        const size_t dd = range.find("..");
        if (dd == std::string::npos) continue;
        char* e1 = nullptr;
        char* e2 = nullptr;
        const long lo = std::strtol(range.c_str(), &e1, 10);
        const long hi = std::strtol(range.c_str() + dd + 2, &e2, 10);
        if (e1 != range.c_str() + dd || e2 == range.c_str() + dd + 2 || *e2 != 0) continue;
        char* e3 = nullptr;
        const std::string defText = trim(cells[4]);  // e3 points into it: not a temporary
        const long def = std::strtol(defText.c_str(), &e3, 10);
        if (*e3 != 0) continue;
        table->push_back(Row{index, id, lo, hi, def});
    }
    for (int part = 0; part < 2; ++part) {
        const std::vector<Row>& rows = part ? partRows : elementRows;
        const int count = part ? int(kPartParamCount) : int(kParamCount);
        if (rows.size() != size_t(count)) {
            ++failures;
            std::printf("  docs/sound-parameters.md: the %s table has %zu rows, want %d\n", part ? "part" : "element", rows.size(), count);
        }
        for (int i = 0; i < count && i < int(rows.size()); ++i) {
            const ParamDef& def = part ? kPartParamDefs[i] : kParamDefs[i];
            const Row& r = rows[i];
            if (r.index != i || r.id != def.id || r.lo != def.lo || r.hi != def.hi || r.def != def.def) {
                ++failures;
                std::printf("  docs/sound-parameters.md: %s row %d is | %ld | %s | %ld..%ld | %ld |, want | %d | %s | %d..%d | %d |\n",
                            part ? "part" : "element", i, r.index, r.id.c_str(), r.lo, r.hi, r.def, i, def.id, def.lo, def.hi, def.def);
            }
        }
    }
}

// Drum kit playback (issue #15, docs/sound-format.md "Drum kits"): a kit's keys are its elements, one per key, and a
// key plays its element's regions as any element's do (element selection does not apply). The regions here share the
// one sample the Rig hands them, so each region's own tune names its pitch and tells which region a key played. A key
// with no element plays nothing, a key past the 32nd (element index 72) plays, and a note-off enters the release.
static void drumKitPlayback() {
    char err[256] = {};
    const std::string head = "oscairn-sampler-sound/1\npart drum_kit=1\nsample sample:" + std::string(64, 'b') + "\n";
    const std::string steady = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=64 receive_note_off=1 ";
    auto element = [&](int key) {
        return "element key_lo=" + std::to_string(key) + " key_hi=" + std::to_string(key) + " " + steady + "\n";
    };
    auto region = [&](int key, int index, int tune, int frames) {
        return "region key=" + std::to_string(key) + "-" + std::to_string(key) + " vel=1-127 root=" + std::to_string(key) +
               " element=" + std::to_string(index) + " sample=0 tune=" + std::to_string(tune) + " loop=0-" + std::to_string(frames) + "\n";
    };
    const int keys[3] = {24, 60, 96};
    auto threeKeys = [&](int frames) {
        std::string text = head;
        for (int k = 0; k < 3; ++k) text += element(keys[k]);
        for (int k = 0; k < 3; ++k) text += region(keys[k], k, 1200 * k, frames);
        return text;
    };
    auto fullKit = [&](int frames) {
        std::string text = head;
        for (int k = 24; k <= 96; ++k) text += element(k);
        for (int k = 24; k <= 96; ++k) text += region(k, k - 24, 0, frames);
        return text;
    };
    for (double sr : {44100.0, 96000.0}) {
        const int frames = int(sr);
        const std::string three = threeKeys(frames), full = fullKit(frames);
        const double want[3] = {0.0, 1200.0, 2400.0};
        for (int k = 0; k < 3; ++k) {
            Rig r(three.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, keys[k], 1.0f);
            const auto o = r.run(int(sr / 2));
            const double got = sineCents(o, int(sr / 10), int(sr / 2), 441, sr);
            if (std::fabs(got - want[k]) > 1.0) { ++failures; std::printf("  kit key %d at %.0f Hz: %.2f cents, want %.0f\n", keys[k], sr, got, want[k]); }
            // note-off enters the release: the output decays after it, not only note-on sounds (both channels: a
            // release that reached only one of them must fail here as well)
            r.core->noteOff(0);
            const auto tail = r.run(int(sr / 2));
            double near = 0, far = 0;
            for (int i = 0; i < int(sr / 20); ++i) near = std::max(near, std::max(std::fabs(double(tail[size_t(2 * i)])), std::fabs(double(tail[size_t(2 * i + 1)]))));
            for (int i = int(sr / 2) - int(sr / 20); i < int(sr / 2); ++i) far = std::max(far, std::max(std::fabs(double(tail[size_t(2 * i)])), std::fabs(double(tail[size_t(2 * i + 1)]))));
            if (!(far < 0.1 * near)) { ++failures; std::printf("  kit key %d at %.0f Hz: release %.4g then %.4g\n", keys[k], sr, near, far); }
        }
        // a key with no element (61) plays nothing
        {
            Rig r(three.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 61, 1.0f);
            const auto o = r.run(int(sr / 4));
            double peak = 0;
            for (float x : o) peak = std::max(peak, std::fabs(double(x)));
            CHECK(peak == 0.0);
        }
        // a full 73-key kit (keys 24-96, one region each): key 96 is element index 72, key 24 element 0
        for (int key : {24, 96}) {
            Rig r(full.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, key, 1.0f);
            const auto o = r.run(int(sr / 4));
            double peak = 0;
            for (float x : o) peak = std::max(peak, std::fabs(double(x)));
            if (!(peak > 0.01)) { ++failures; std::printf("  full kit key %d at %.0f Hz: peak %.4g\n", key, sr, peak); }
            const double got = sineCents(o, int(sr / 10), int(sr / 4) - 1, 441, sr);
            if (std::fabs(got) > 1.0) { ++failures; std::printf("  full kit key %d at %.0f Hz: %.2f cents, want 0\n", key, sr, got); }
        }
        // the element level offset (the Element 1-32 Level parameters) does not reach a kit's keys past the 32nd:
        // elementOffset_ is [kMaxSounds][kElementLevels] (pcore.h), so element 32 (the first past the end) and 72 (the
        // last) on sound 0 read sound 1's element 0 and sound 2's element 8 unless control()'s guard holds; a voice
        // reads the element offsets only with mods (offsetOn_), so both voices get the same sound offset and only b's
        // element offset differs
        for (int key : {56, 96}) {
            Rig a(full.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            Rig b(full.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            for (Rig* r : {&a, &b}) { r->core->setGain(0, 1, 0); r->core->setOffset(0, laws::BoxLevel, 1.0f); }
            b.core->setElementOffset(uint32_t(key - 24) / kElementLevels, uint32_t(key - 24) % kElementLevels, -1200.0f);
            a.core->noteOn(0, 0, 0, key, 1.0f);
            b.core->noteOn(0, 0, 0, key, 1.0f);
            CHECK(a.run(int(sr / 4)) == b.run(int(sr / 4)));
        }
    }
    // waveform-backed drum keys: expand() selects the key bank covering MIDI note 60 (C3) regardless of which key
    // (24..96) holds it, maps the region to [key, key] with root=key, and folds 60 - b.root into transpose alongside
    // coarse tune; compile() accepts the expanded kit and notCovered() reports none of drum_kit, receive_note_off or
    // alternate_group (key_output remains reported when non-zero)
    {
        const std::string wid(64, 'a');
        const std::string wtxt =
            "oscairn-sampler-sound/1\npart drum_kit=1\nwaveform " + wid + "\n"
            "element key_lo=24 key_hi=24 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 receive_note_off=1\n"
            "element key_lo=60 key_hi=60 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n"
            "element key_lo=96 key_hi=96 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 coarse=12 fine=32\n";
        std::unique_ptr<SoundData> d(new SoundData), ex(new SoundData);
        CHECK(readText(wtxt.c_str(), *d, err, sizeof err));
        Gap gaps[64];
        uint32_t ng = notCovered(*d, gaps, 64);
        bool badGap = false;
        for (uint32_t i = 0; i < ng && i < 64; ++i)
            badGap |= (gaps[i].part && gaps[i].param == PartDrumKit) ||
                      (!gaps[i].part && (gaps[i].param == ReceiveNoteOff || gaps[i].param == AlternateGroup));
        CHECK(!badGap);
        // multi-bank waveform: low bank 0..58 (sample 0, root 48), mid bank 59..65 (sample 1, root 61), high bank 66..127 (sample 2, root 72)
        const std::string s0 = "sample:" + std::string(64, '1');
        const std::string s1 = "sample:" + std::string(64, '2');
        const std::string s2 = "sample:" + std::string(64, '3');
        const char* refs[3] = {s0.c_str(), s1.c_str(), s2.c_str()};
        KeyBank banks[3] = {
            {0, 58, 1, 127, 48, 0, 1, 0, 0, 0, 0, 0, 44100, 0, 44100},
            {59, 65, 1, 127, 61, 0, 1, 1, 0, 0, 0, 0, 44100, 0, 44100},
            {66, 127, 1, 127, 72, 0, 1, 2, 0, 0, 0, 0, 44100, 0, 44100},
        };
        WaveformData wd{banks, 3, refs, 3};
        CHECK(expand(*d, &wd, *ex, err, sizeof err) && ex->regions == 3);
        // key 24 and key 60 pick mid bank (root 61) -> transpose = 60 - 61 = -1
        CHECK(ex->region[0].loKey == 24 && ex->region[0].hiKey == 24 && ex->region[0].root == 24 && ex->region[0].transpose == -1 && !std::strcmp(ex->ref[ex->region[0].sample], s1.c_str()));
        CHECK(ex->region[1].loKey == 60 && ex->region[1].hiKey == 60 && ex->region[1].root == 60 && ex->region[1].transpose == -1 && !std::strcmp(ex->ref[ex->region[1].sample], s1.c_str()));
        // key 96 with coarse=12 shifts 60+12=72 -> picks high bank (root 72) -> transpose = 12 + (60 - 72) = 0, fine=32 -> +5000 (50 cents)
        CHECK(ex->region[2].loKey == 96 && ex->region[2].hiKey == 96 && ex->region[2].root == 96 && ex->region[2].transpose == 0 && ex->region[2].tune == 5000 && !std::strcmp(ex->ref[ex->region[2].sample], s2.c_str()));
        // compile & render the expanded kit at 48 kHz
        std::vector<int16_t> pcmData(44100 + kGuardPre + kGuardPost, 0);
        auto src = sine(44100, 440, 44100.0, 16384);
        std::memcpy(pcmData.data() + kGuardPre, src.data(), 44100 * sizeof(int16_t));
        SampleView sv{}; sv.data = pcmData.data() + kGuardPre; sv.frames = 44100; sv.channels = 1; sv.rate = 44100.0f;
        SampleView views[3] = {sv, sv, sv};
        std::unique_ptr<Compiled> c(new Compiled);
        CHECK(compile(*ex, views, *c, err, sizeof err));
        std::unique_ptr<Core> core(new Core);
        core->prepare(48000.0);
        core->install(0, c.get());
        core->setGain(0, 1, 0);
        auto renderMono = [&](int frames) {
            std::vector<float> L(size_t(frames), 0.f), R(size_t(frames), 0.f);
            for (int off = 0; off < frames; off += 128)
                core->render(L.data() + off, R.data() + off, uint32_t(std::min(128, frames - off)), 0);
            std::vector<float> out(size_t(frames * 2));
            for (int i = 0; i < frames; ++i) { out[size_t(2 * i)] = L[size_t(i)]; out[size_t(2 * i + 1)] = R[size_t(i)]; }
            return out;
        };
        core->noteOn(0, 0, 0, 24, 1.0f);
        auto o24 = renderMono(24000);
        NEAR(sineCents(o24, 4800, 24000, 440, 48000.0), -100.0, 1.0);
        core->kill(0);
        core->noteOn(0, 0, 0, 96, 1.0f);
        auto o96 = renderMono(24000);
        NEAR(sineCents(o96, 4800, 24000, 440, 48000.0), 50.0, 1.0);
        core->kill(0);
    }
    // receive_note_off (0 ignores note-off; 1 fades at 25 ms/60 dB), alternate_group choke, and per-key key_assign
    {
        const double sr = 48000.0;
        const int frames = int(sr);
        const std::string t =
            head +
            "element key_lo=36 key_hi=36 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 key_assign=0\n"
            "element key_lo=38 key_hi=38 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 receive_note_off=1\n"
            "element key_lo=42 key_hi=42 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n"
            "element key_lo=46 key_hi=46 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n"
            "element key_lo=49 key_hi=49 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=2\n" +
            region(36, 0, 0, frames) + region(38, 1, 0, frames) + region(42, 2, 1200, frames) +
            region(46, 3, 0, frames) + region(49, 4, 700, frames);
        auto peakOf = [](const std::vector<float>& o, int a, int b) {
            double p = 0;
            for (int i = a; i < b; ++i) p = std::max(p, std::fabs(double(o[size_t(2 * i)])));
            return p;
        };
        // receive_note_off=0 (key 36) ignores noteOff
        {
            Rig r(t.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 36, 1.0f);
            const auto before = r.run(4800);
            r.core->noteOff(0);
            const auto after = r.run(12000);
            CHECK(r.core->voice(0).sounding);
            CHECK(peakOf(after, 7200, 12000) > 0.9 * peakOf(before, 2400, 4800));
        }
        // receive_note_off=1 (key 38) fades out rapidly on noteOff (25 ms/60 dB -> gone well within 100 ms)
        {
            Rig r(t.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 38, 1.0f);
            r.run(4800);
            r.core->noteOff(0);
            r.run(4800);  // 100 ms
            CHECK(!r.core->voice(0).sounding);
        }
        // alternate_group=1: key 42 chokes key 46; group 2 (key 49) does not choke group 1
        {
            Rig r(t.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 46, 1.0f);  // open HH, group 1
            r.run(4800);
            r.core->noteOn(1, 0, 0, 49, 1.0f);  // crash, group 2 -> must NOT choke slot 0
            r.run(4800);
            CHECK(r.core->voice(0).sounding && r.core->voice(1).sounding);
            r.core->noteOn(2, 0, 0, 42, 1.0f);  // closed HH, group 1 -> MUST choke slot 0
            r.run(4800);  // 100 ms
            CHECK(!r.core->voice(0).sounding && r.core->voice(1).sounding && r.core->voice(2).sounding);
        }
        // per-key key_assign: 0 (single, key 36) chokes earlier strike; 1 (multi, key 38) stacks
        {
            Rig r(t.c_str(), sine(frames, 441, sr, 16384), float(sr), sr);
            r.core->setGain(0, 1, 0);
            r.core->noteOn(0, 0, 0, 36, 1.0f);
            r.run(4800);
            r.core->noteOn(1, 0, 0, 36, 1.0f);
            r.run(4800);
            CHECK(!r.core->voice(0).sounding && r.core->voice(1).sounding);
            r.core->noteOn(2, 0, 0, 38, 1.0f);
            r.run(4800);
            r.core->noteOn(3, 0, 0, 38, 1.0f);
            r.run(4800);
            CHECK(r.core->voice(2).sounding && r.core->voice(3).sounding);
        }
    }
}

// Batch 1 laws (#69, #6, #16, #58, #18): filter type 21 + EQ, scaling pan, detune, fine key follow,
// part LFO random speed & pan ratio, part offset parameters, full-pool voice stealing, key-off level.
static void batch1Laws() {
    // 1. Measured scalar laws
    CHECK(laws::detuneCents(0) == 0.0f);
    CHECK(laws::detuneCents(-128) == -50.0f);
    CHECK(laws::detuneCents(127) == 50.0f);
    CHECK(laws::detuneCents(126) == 49.0f);
    CHECK(laws::detuneCents(64) == 25.0f);
    CHECK(laws::detuneCents(50) == 19.0f);
    CHECK(laws::detuneCents(32) == 12.0f);
    CHECK(laws::detuneCents(10) == 3.0f);
    CHECK(laws::scalingPanSteps(0, 24) == 0);
    CHECK(laws::scalingPanSteps(63, 60) == 0);
    CHECK(laws::scalingPanSteps(63, 48) == -24);
    CHECK(laws::scalingPanSteps(-64, 48) == 24);
    CHECK(laws::scalingPanSteps(32, 96) == 32);
    CHECK(laws::fineKeyFollowCents(0, 63, 96) == 0.0f);
    CHECK(laws::fineKeyFollowCents(63, 0, 96) == 0.0f);
    CHECK(laws::fineKeyFollowCents(63, 63, 72) == 18.0f);
    CHECK(laws::fineKeyFollowCents(63, 63, 96) == 55.0f);
    CHECK(laws::fineKeyFollowCents(63, -64, 96) == -55.0f);

    // 2. Filter type 21 + element EQ (notCovered clean, and EQ actually shapes audio)
    const char* t21Flat = "oscairn-sampler-sound/0\nsample s\nelement fil_type=21 eq_type=1 eq_q=16 eq_freq1=140 eq_gain1=64\nregion key=0-127 root=60 element=0 sample=0\n";
    const char* t21Boost = "oscairn-sampler-sound/0\nsample s\nelement fil_type=21 eq_type=1 eq_q=16 eq_freq1=140 eq_gain1=96\nregion key=0-127 root=60 element=0 sample=0\n";
    std::unique_ptr<SoundData> d(new SoundData);
    Gap gaps[32];
    CHECK(readText(t21Boost, *d, nullptr, 0));
    CHECK(notCovered(*d, gaps, 32) == 0);
    Rig rf(t21Flat, sine(4800, 1000, 48000, 8192), 48000.f, 48000);
    Rig rb(t21Boost, sine(4800, 1000, 48000, 8192), 48000.f, 48000);
    rf.core->noteOn(0, 0, 0, 72, 1.0f); rb.core->noteOn(0, 0, 0, 72, 1.0f);
    const auto of = rf.run(2400), ob = rb.run(2400);
    double ef = 0, eb = 0;
    for (int i = 400; i < 2400; ++i) { ef += of[i] * of[i]; eb += ob[i] * ob[i]; }
    CHECK(eb > ef * 1.1);

    // 3. Part LFO random speed + pan ratio (notCovered clean, finite output)
    const char* plfoRnd = "oscairn-sampler-sound/0\nsample s\npart plfo_wave=6 plfo_speed=48 plfo_dst1=68 plfo_depth1=64 plfo_random_speed=64\n"
                          "element fil_type=18 plfo_ratio1=32\nregion key=0-127 root=60 element=0 sample=0\n";
    CHECK(readText(plfoRnd, *d, nullptr, 0));
    CHECK(notCovered(*d, gaps, 32) == 0);
    Rig rl(plfoRnd, sine(48000, 440, 48000, 8192), 48000.f, 48000);
    rl.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto ol = rl.run(8192);
    for (float x : ol) CHECK(std::isfinite(x));

    // 4. Part offsets (live cutoff and AEG sustain)
    const char* filtSnd = "oscairn-sampler-sound/0\nsample s\nelement fil_type=0 fil_cutoff=400 fileg_depth=0 ampeg_attack=0 ampeg_decay1=0 ampeg_decay1_level=80 ampeg_decay2=0 ampeg_decay2_level=80\n"
                          "region key=0-127 root=60 element=0 sample=0\n";
    Rig ra(filtSnd, sine(16384, 2000, 48000, 8192), 48000.f, 48000);
    Rig rc(filtSnd, sine(16384, 2000, 48000, 8192), 48000.f, 48000);
    ra.core->noteOn(0, 0, 0, 60, 1.0f); rc.core->noteOn(0, 0, 0, 60, 1.0f);
    ra.run(512); rc.run(512);
    rc.core->setPartOffset(0, Core::PartOffCutoff, 40);
    const auto oa = ra.run(1024), oc = rc.run(1024);
    double ea = 0, ec = 0;
    for (int i = 256; i < 1024; ++i) { ea += oa[i] * oa[i]; ec += oc[i] * oc[i]; }
    CHECK(ec > ea * 2.0);
    rc.core->setPartOffset(0, Core::PartOffAegSustain, -20);
    const auto os = rc.run(1024);
    double es = 0;
    for (int i = 256; i < 1024; ++i) es += os[i] * os[i];
    CHECK(es < ec * 0.5);

    // 5. Full-pool voice stealing (#58): steals releasing layer before active, newest note sounds
    std::string poolSnd = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=100\n";
    const uint32_t perNote = kPoolVoices / 32;  // 4 layers per note -> 32 notes fill 128
    for (uint32_t k = 0; k < perNote; ++k) poolSnd += "region key=0-127 root=60 element=0 sample=0\n";
    Rig rp(poolSnd.c_str(), constant(48000, 16384), 48000.f, 48000);
    for (uint32_t v = 0; v < 32; ++v) rp.core->noteOn(v, 0, 0, 60, 1.0f);
    rp.run(128);
    CHECK(rp.core->elementVoices() == kPoolVoices);
    rp.core->noteOff(5);  // mark slot 5 releasing
    rp.run(128);
    rp.core->noteOn(32, 0, 0, 72, 1.0f);  // must steal slot 5's releasing layers, keeping slot 32 alive
    CHECK(rp.core->elementVoices() == kPoolVoices);
    CHECK(rp.core->skippedNotes() == perNote);
    CHECK(rp.core->voice(32).sounding);
    CHECK(!rp.core->voice(5).sounding);
    CHECK(rp.core->voice(0).sounding);  // active slot 0 was NOT stolen
    const auto op = rp.run(256);
    for (float x : op) CHECK(std::isfinite(x));

    // 6. Key-off element level (#18): matches normal element level at same amp_level
    const char* koNorm = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 amp_level=100 element_number=1\nregion key=0-127 root=60 element=0 sample=0\n";
    const char* koTrig = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 amp_level=100 element_number=1 xa_control=2\nregion key=0-127 root=60 element=0 sample=0\n";
    Rig rkn(koNorm, constant(48000, 16384), 48000.f, 48000);
    Rig rkt(koTrig, constant(48000, 16384), 48000.f, 48000);
    rkn.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto okn = rkn.run(1024);
    rkt.core->noteOn(0, 0, 0, 60, 1.0f);
    rkt.run(256);
    rkt.core->noteOff(0);
    const auto okt = rkt.run(1024);
    CHECK(std::fabs(okn[512] - okt[512]) < 1e-4f);
}

static void batch2Filters() {
    auto toneRms = [](int type, int cutoff, int res, int dist, double hz, double sr = 44100.0) {
        const size_t n = size_t(sr * 0.25);
        std::vector<int16_t> s(n);
        for (size_t i = 0; i < n; ++i) s[i] = int16_t(std::lround(16000.0 * std::sin(2.0 * 3.141592653589793 * hz * double(i) / sr)));
        char txt[256];
        std::snprintf(txt, sizeof txt,
            "oscairn-sampler-sound/0\nsample s\nelement fil_type=%d fil_cutoff=%d fil_resonance=%d fil_distance=%d fil_keyfollow=64 fileg_depth=0 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n",
            type, cutoff, res, dist);
        Rig r(txt, s, float(sr), sr);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o = r.run(uint32_t(n));
        double sum = 0;
        const size_t a = n / 2;
        for (size_t i = a; i < n; ++i) {
            CHECK(std::isfinite(o[i]));
            sum += double(o[i]) * double(o[i]);
        }
        return std::sqrt(sum / double(n - a));
    };
    // Type 9 is exact bypass thru (matches type 18)
    CHECK(std::fabs(toneRms(9, 256, 64, 0, 440.0) - toneRms(18, 256, 64, 0, 440.0)) < 1e-6);
    // Type 11 (single BPF) is half the amplitude of type 16 (dual BPF) at distance 0
    const double b1 = toneRms(11, 512, 0, 0, 445.9);
    const double b2 = toneRms(16, 512, 0, 0, 445.9);
    CHECK(b1 > 0 && std::fabs(b2 / b1 - 2.0) < 0.02);
    // Type 12 (BEF12) cuts deeper than type 13 (BEF6) on the skirt (334 Hz), and both null at cutoff (445.9 Hz)
    const double n1 = toneRms(13, 512, 0, 0, 445.9);
    const double n2 = toneRms(12, 512, 0, 0, 445.9);
    const double nPass = toneRms(13, 512, 0, 0, 4000.0);
    CHECK(n1 < nPass * 0.01 && n2 < nPass * 0.01);
    CHECK(toneRms(12, 512, 0, 0, 334.0) < toneRms(13, 512, 0, 0, 334.0) * 0.6);
    // Type 16 with distance +32 (+2400 cents -> ~1784 Hz) boosts 1784 Hz relative to distance 0
    CHECK(toneRms(16, 512, 32, 32, 1784.0) > toneRms(16, 512, 32, 0, 1784.0) * 1.8);
    // Type 14 (DualLPF) at distance +32 boosts 1784 Hz; type 15 (DualHPF) at distance -32 boosts 111 Hz
    CHECK(toneRms(14, 512, 32, 32, 1784.0) > toneRms(14, 512, 32, 0, 1784.0) * 3.0);
    CHECK(toneRms(15, 512, 32, -32, 111.0) > toneRms(15, 512, 32, 0, 111.0) * 3.0);
    // Type 17 (DualBEF) at distance 0 matches type 12; at distance +32 notches 1784 Hz too
    CHECK(std::fabs(toneRms(17, 512, 0, 0, 445.9) - n2) < 1e-5);
    CHECK(toneRms(17, 512, 32, 32, 1784.0) < toneRms(17, 512, 32, 0, 1784.0) * 0.2);
    // Types 19 and 20 (LPF12+BPF6) match each other and pass DC/low + shifted band
    CHECK(std::fabs(toneRms(19, 512, 0, 0, 445.9) - toneRms(20, 512, 0, 0, 445.9)) < 1e-6);
    CHECK(toneRms(19, 512, 32, 32, 1784.0) > toneRms(19, 512, 32, 0, 1784.0) * 2.0);
    // 96 kHz stability across all newly added types
    for (int ft : {11, 12, 13, 14, 15, 16, 17, 19, 20}) {
        const double v = toneRms(ft, 512, 64, 16, 445.9, 96000.0);
        CHECK(std::isfinite(v) && v < 64.0);
    }
}

static void batch2Mod() {
    // 1. Law values
    CHECK(laws::lfoDest(67) == laws::LfoResonance);
    CHECK(laws::lfoDest(69) == laws::LfoElfoSpeed);
    CHECK(laws::lfoDest(0) < 0);  // host-owned insertion FX
    CHECK(std::fabs(laws::partLfoDepth(laws::LfoResonance, 32) - 16.0f) < 1e-5f);
    CHECK(std::fabs(laws::partLfoDepth(laws::LfoElfoSpeed, 64) - 64.0f) < 1e-5f);
    CHECK(laws::elfoSpeedHz(4.848f, -64.0f) == 0.0f);
    CHECK(std::fabs(laws::elfoSpeedHz(4.848f, 0.0f) - 4.848f) < 1e-5f);
    CHECK(laws::elfoSpeedHz(4.848f, 63.0f) > 20.0f);
    CHECK(laws::boxDest(54) == laws::BoxPartPitch && laws::kBoxSpan[laws::BoxPartPitch] == 8192);
    CHECK(laws::boxDest(56) == laws::BoxLfoSpeed && laws::kBoxSpan[laws::BoxLfoSpeed] == 64);
    CHECK(laws::boxDest(61) == laws::BoxPan && laws::kBoxSpan[laws::BoxPan] == 128);
    CHECK(laws::boxDest(63) == laws::BoxElfoSpeed && laws::kBoxSpan[laws::BoxElfoSpeed] == 128);
    CHECK(laws::boxDest(66) == laws::BoxElfoFilter && laws::kBoxSpan[laws::BoxElfoFilter] == 128);

    // 2. Box 61 (Element Pan) moves stereo balance live
    const char* panSnd = "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=61 box1_ratio=127\nelement fil_type=18 amp_pan=64 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    Rig rpan(panSnd, constant(48000, 16384), 48000.f, 48000);
    rpan.core->noteOn(0, 0, 0, 60, 1.0f);
    rpan.core->setModWheel(0, 1.0f);
    std::vector<float> L(512), R(512);
    rpan.core->render(L.data(), R.data(), 512, 0);
    CHECK(R[400] > 0.05f && L[400] < R[400] * 0.01f);

    // 3. Box 53 (Mono/Poly) switches poly -> mono on negative ratio
    const char* mpSnd = "oscairn-sampler-sound/0\nsample s\npart mono=0 box1_src=1 box1_dst=53 box1_ratio=-64\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    Rig rmp(mpSnd, constant(48000, 16384), 48000.f, 48000);
    rmp.core->setModWheel(0, 1.0f);
    rmp.core->noteOn(0, 0, 0, 60, 1.0f);
    rmp.run(256);
    rmp.core->noteOn(1, 0, 0, 67, 1.0f);
    rmp.run(1024);
    CHECK(rmp.core->voice(0).level < 1e-4f && rmp.core->voice(1).sounding);

    // 4. Box 54 (Part Pitch) shifts pitch by ~2016 cents at ratio +63, wheel 32/127
    const size_t sn = 48000;
    std::vector<int16_t> sine(sn);
    for (size_t i = 0; i < sn; ++i) sine[i] = int16_t(std::lround(16000.0 * std::sin(2.0 * 3.141592653589793 * 261.6256 * double(i) / 48000.0)));
    const char* ppSnd = "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=54 box1_ratio=63\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
    Rig rpp(ppSnd, sine, 48000.f, 48000);
    rpp.core->setModWheel(0, 32.0f / 127.0f);
    rpp.core->noteOn(0, 0, 0, 60, 1.0f);
    const auto opp = rpp.run(8192);
    int zc = 0;
    for (size_t i = 2000; i < 6800; i += 2) if (opp[i] <= 0 && opp[i + 2] > 0) ++zc;
    const double hz = double(zc) * 20.0;  // 2400 stereo frames = 0.05s window
    const double cents = 1200.0 * std::log2(hz / 261.6256);
    CHECK(std::fabs(cents - 2016.0) < 35.0);

    // 5. Part LFO destination 67 (Resonance) with depth ratio 0 is inert vs ratio 127
    auto plfoResSwing = [&](int ratio) {
        char txt[512];
        std::snprintf(txt, sizeof txt,
            "oscairn-sampler-sound/0\nsample s\npart plfo_wave=6 plfo_speed=40 plfo_dst1=67 plfo_depth1=32\nelement fil_type=0 fil_cutoff=512 fil_resonance=32 fil_keyfollow=64 fileg_depth=0 plfo_ratio1=%d amp_level=60 ampeg_attack=0\nregion key=0-127 root=69 loop=0-44100 element=0 sample=0\n",
            ratio);
        std::vector<int16_t> s440(44100);
        for (size_t i = 0; i < 44100; ++i) s440[i] = int16_t(std::lround(16000.0 * std::sin(2.0 * 3.141592653589793 * 440.0 * double(i) / 44100.0)));
        Rig r(txt, s440, 44100.f, 44100);
        r.core->noteOn(0, 0, 0, 69, 1.0f);
        const auto o = r.run(44100);
        double lo = 1e9, hi = 0;
        for (size_t i = 8000; i + 2000 < 44100; i += 2000) {
            double e = 0;
            for (size_t k = 0; k < 2000; ++k) e += double(o[i + k]) * double(o[i + k]);
            e = std::sqrt(e / 2000.0);
            lo = std::min(lo, e); hi = std::max(hi, e);
        }
        return hi / std::max(lo, 1e-9);
    };
    CHECK(plfoResSwing(0) < 1.05);
    CHECK(plfoResSwing(127) > 6.0);
    CHECK(plfoResSwing(64) > 2.0 && plfoResSwing(64) < plfoResSwing(127) * 0.7);
}

// Controller boxes 17-32 (appended parameters + switches), box destinations 62 (key-on delay) and 69 (PEG depth),
// and part LFO phase offset with reset off.
static void sweepModAndBoxes() {
    CHECK(laws::boxDest(62) == laws::BoxKeyOnDelay && laws::kBoxSpan[laws::BoxKeyOnDelay] == 128);
    CHECK(laws::boxDest(69) == laws::BoxPegDepth && laws::kBoxSpan[laws::BoxPegDepth] == 64);

    // 1. Boxes 17-32: box17 and box32 are parsed, covered, affect sound, and respect box_sw17 / box_sw32.
    {
        auto rms = [](const char* part, const char* el, float wheel) {
            char txt[512];
            std::snprintf(txt, sizeof txt,
                "oscairn-sampler-sound/0\nsample s\npart %s\nelement %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
                part, el);
            Rig r(txt, constant(48000, 16384), 48000.f, 48000);
            r.core->setModWheel(0, wheel);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(512);
            double s = 0;
            for (size_t i = 0; i < o.size(); i += 2) s += double(o[i]) * o[i];
            return std::sqrt(s / 512.0);
        };
        const double base = rms("", "fil_type=18 amp_level=100 ampeg_attack=0", 1.0f);
        const double boosted17 = rms("box17_src=1 box17_dst=60 box17_ratio=32", "fil_type=18 amp_level=100 ampeg_attack=0", 1.0f);
        const double muted17 = rms("box17_src=1 box17_dst=60 box17_ratio=32", "fil_type=18 amp_level=100 ampeg_attack=0 box_sw17=0", 1.0f);
        const double boosted32 = rms("box32_src=1 box32_dst=60 box32_ratio=32", "fil_type=18 amp_level=100 ampeg_attack=0", 1.0f);
        const double muted32 = rms("box32_src=1 box32_dst=60 box32_ratio=32", "fil_type=18 amp_level=100 ampeg_attack=0 box_sw32=0", 1.0f);
        CHECK(boosted17 > base * 1.5 && std::fabs(muted17 - base) < 1e-6);
        CHECK(boosted32 > base * 1.5 && std::fabs(muted32 - base) < 1e-6);
        std::unique_ptr<SoundData> d(new SoundData);
        char err[256];
        CHECK(readText("oscairn-sampler-sound/0\nsample s\npart box20_src=1 box20_dst=377 box20_ratio=16\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        Gap g[8];
        CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartBox20Dst);
        CHECK(readText("oscairn-sampler-sound/0\nsample s\npart box20_src=1 box20_dst=62 box20_ratio=16\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);
    }

    // 2. Box dest 62 (element key-on delay time): positive box delays onset; wheel 0 leaves immediate onset.
    {
        auto firstNonZero = [](float wheel) {
            const char* txt = "oscairn-sampler-sound/0\nsample s\n"
                              "part box1_src=1 box1_dst=62 box1_ratio=4\n"
                              "element fil_type=18 ampeg_attack=0\n"
                              "region key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
            Rig r(txt, constant(48000, 16384), 48000.f, 48000);
            r.core->setModWheel(0, wheel);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(16000);
            for (size_t i = 0; i < o.size(); i += 2) if (std::fabs(o[i]) > 1e-5f) return int(i / 2);
            return -1;
        };
        const int t0 = firstNonZero(0.0f), t1 = firstNonZero(1.0f);
        CHECK(t0 >= 0 && t0 < 16 && t1 > t0 + 100);
    }

    // 3. Box dest 69 (element PEG depth): matches static pitcheg_depth=32 when box adds +32.
    {
        auto holdCents = [](float wheel) {
            const char* txt = "oscairn-sampler-sound/0\nsample s\n"
                              "part box1_src=1 box1_dst=69 box1_ratio=32\n"
                              "element fil_type=18 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitcheg_depth=0 pitcheg_hold=16 pitcheg_hold_level=160 pitcheg_attack=20\n"
                              "region key=0-127 root=60 loop=0-44100 element=0 sample=0\n";
            Rig r(txt, sine(44100, 441, 44100, 16384), 44100.f, 44100);
            r.core->setModWheel(0, wheel);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(2048);
            return sineCents(o, 50, 1000, 441, 44100);
        };
        NEAR(holdCents(0.0f), 0.0, 1.0);
        NEAR(holdCents(1.0f), laws::pitchLevelCents(160, 32), 3.0);
    }

    // 4. Part LFO phase offset (plfo_phase_offset) with reset off: not reported, and +180 deg inverts square LFO phase.
    {
        std::unique_ptr<SoundData> d(new SoundData);
        char err[256];
        const char* txt = "oscairn-sampler-sound/0\nsample s\n"
                          "part plfo_keyon_reset=0 plfo_wave=6 plfo_speed=32 plfo_dst1=64 plfo_depth1=64\n"
                          "element plfo_phase_offset=0\n"
                          "element plfo_phase_offset=3\n"
                          "region element=0 sample=0\n"
                          "region element=1 sample=0\n";
        CHECK(readText(txt, *d, err, sizeof err));
        Gap g[8];
        CHECK(notCovered(*d, g, 8) == 0);
        auto sumWindow = [](int offset) {
            char s[512];
            std::snprintf(s, sizeof s,
                "oscairn-sampler-sound/0\nsample s\n"
                "part plfo_keyon_reset=0 plfo_wave=6 plfo_speed=16 plfo_dst1=64 plfo_depth1=127\n"
                "element fil_type=18 amp_level=100 ampeg_attack=0 plfo_phase_offset=%d\n"
                "region key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
                offset);
            Rig r(s, constant(48000, 16384), 48000.f, 48000);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(2048);
            double sum = 0;
            for (size_t i = 2048; i < o.size(); i += 2) sum += double(o[i]) * o[i];
            return sum;
        };
        const double e0 = sumWindow(0), e3 = sumWindow(3);
        CHECK(e0 > e3 * 2.0 || e3 > e0 * 2.0);
    }
}

// Issue #90: key-on delay of a note length at tempo, negative element LFO amplitude ratio,
// micro tuning preset scales 1-12, and pitch bend range -48..+24 (upper and lower).
static void issue90SmallGaps() {
    std::unique_ptr<SoundData> d(new SoundData);
    char err[256];
    Gap g[8];

    // 1. Key-on delay of a note length at tempo (keyon_delay_note 5-21)
    {
        for (int nl : {5, 8, 11, 14, 17, 21}) {
            char txt[256];
            std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\nelement keyon_delay_note=%d\nregion element=0 sample=0\n", nl);
            CHECK(readText(txt, *d, err, sizeof err));
            CHECK(notCovered(*d, g, 8) == 0);
        }
        auto onsetOf = [](int noteLen, double bpm, bool releaseEarly) {
            char txt[256];
            std::snprintf(txt, sizeof txt,
                "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 keyon_delay_note=%d\n"
                "region key=0-127 root=60 loop=0-48000 element=0 sample=0\n", noteLen);
            Rig r(txt, constant(48000, 16384), 48000.f, 48000);
            r.core->setTempo(bpm);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            if (releaseEarly) {
                r.run(1000);
                r.core->noteOff(0);
            }
            const auto o = r.run(10000);
            for (size_t f = 0; f < o.size() / 2; ++f)
                if (std::fabs(o[2 * f]) > 1e-4f) return int(f);
            return -1;
        };
        // 16th note (5) = 0.25 beats: 6000 frames at 120 BPM / 48 kHz, 3000 frames at 240 BPM / 48 kHz
        CHECK(std::abs(onsetOf(5, 120.0, false) - 6000) <= 2);
        CHECK(std::abs(onsetOf(5, 240.0, false) - 3000) <= 2);
        // Releasing before the delay expires cancels the pending layer
        CHECK(onsetOf(5, 120.0, true) == -1);
    }

    // 2. Negative element LFO amplitude ratio (elfo_amp_ratio < 0 and box dst 65 ratio < 0)
    {
        CHECK(readText("oscairn-sampler-sound/0\nsample s\nelement elfo_amp_ratio=-32\nregion element=0 sample=0\n", *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);
        CHECK(readText("oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=65 box1_ratio=-32\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);

        auto swingRatio = [](const char* snd, float knob1, float wheel) {
            Rig r(snd, constant(48000, 16384), 48000.f, 48000);
            r.core->setControl(0, 8, knob1);
            r.core->setModWheel(0, wheel);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(24000);  // 0.5 s (> 2 cycles at 4.848 Hz)
            float hi = 0.0f, lo = 1e9f;
            for (size_t f = 2000; f < o.size() / 2; ++f) {
                const float a = std::fabs(o[2 * f]);
                if (a > hi) hi = a;
                if (a < lo) lo = a;
            }
            return lo > 1e-6f ? hi / lo : 1e9f;
        };
        // Standalone negative elfo_amp_ratio gives no amplitude modulation
        const char* negElfo = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 elfo_amp_ratio=-32\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        CHECK(swingRatio(negElfo, 0.5f, 1.0f) < 1.02f);
        // Negative box on dst 65 cancels positive box on dst 65 linearly
        const char* cancelBox = "oscairn-sampler-sound/0\nsample s\n"
            "part knob1=1023 box1_src=8 box1_dst=65 box1_ratio=32 box2_src=1 box2_dst=65 box2_ratio=-32\n"
            "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        CHECK(swingRatio(cancelBox, 1.0f, 0.0f) > 3.0f);
        CHECK(swingRatio(cancelBox, 1.0f, 1.0f) < 1.02f);
    }

    // 3. Micro tuning preset scales 1-12 (user/library tables 13-212 reported)
    {
        for (int sc = 0; sc <= 12; ++sc) {
            char txt[256];
            std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart tuning_scale=%d tuning_root=4\nelement\nregion element=0 sample=0\n", sc);
            CHECK(readText(txt, *d, err, sizeof err));
            CHECK(notCovered(*d, g, 8) == 0);
        }
        CHECK(readText("oscairn-sampler-sound/0\nsample s\npart tuning_scale=13\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartTuningScale);

        CHECK(std::fabs(laws::microTuningCents(1, 0, 60) - 15.7f) < 0.05f);
        CHECK(std::fabs(laws::microTuningCents(1, 0, 69)) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(1, 4, 60) - (-24.9f)) < 0.05f);
        CHECK(std::fabs(laws::microTuningCents(6, 5, 66) - 50.0f) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(7, 0, 60) - 600.0f) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(8, 7, 84) - (-1500.0f)) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(9, 4, 61) - (-99.7f)) < 0.05f);
        CHECK(std::fabs(laws::microTuningCents(10, 3, 60) - 50.0f) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(10, 3, 69)) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(12, 9, 63) - (-50.0f)) < 0.01f);
        CHECK(std::fabs(laws::microTuningCents(13, 0, 62)) < 0.01f);

        auto measureHz = [](const char* snd, float bend) {
            Rig r(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.f, 48000);
            r.core->setPitchBend(0, bend);
            r.core->noteOn(0, 0, 0, 60, 1.0f);
            const auto o = r.run(12000);
            int first = -1, last = -1, zc = 0;
            for (int f = 1000; f < 11000; ++f)
                if (o[2 * (f - 1)] <= 0.0f && o[2 * f] > 0.0f) {
                    if (first < 0) first = f;
                    last = f;
                    ++zc;
                }
            return zc > 2 ? 48000.0 * double(zc - 1) / double(last - first) : 0.0;
        };
        const double baseHz = measureHz(
            "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", 0.0f);
        // Scale 7 (1/4 tone) at key 60 shifts +600 cents (sqrt(2) * baseHz)
        const double qtoneHz = measureHz(
            "oscairn-sampler-sound/0\nsample s\npart tuning_scale=7\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", 0.0f);
        CHECK(std::fabs(1200.0 * std::log2(qtoneHz / baseHz) - 600.0) < 2.0);
        // Drum kit ignores micro tuning
        const std::string kitSnd = "oscairn-sampler-sound/1\nsample sample:" + std::string(64, 'b') + "\npart drum_kit=1 tuning_scale=7\nelement key_lo=60 key_hi=60 fil_type=18 ampeg_attack=0\nregion key=60-60 root=60 loop=0-48000 element=0 sample=0\n";
        const double kitHz = measureHz(kitSnd.c_str(), 0.0f);
        CHECK(std::fabs(1200.0 * std::log2(kitHz / baseHz)) < 2.0);

        // 4. Pitch bend range -48..+24 (positive bend_down bends up; negative bend_up bends down)
        CHECK(readText("oscairn-sampler-sound/0\nsample s\npart bend_up=-12 bend_down=12\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);
        const char* invBend = "oscairn-sampler-sound/0\nsample s\npart bend_up=-12 bend_down=12\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        const double downHz = measureHz(invBend, -1.0f);
        const double upHz = measureHz(invBend, 1.0f);
        CHECK(std::fabs(1200.0 * std::log2(downHz / baseHz) - 1200.0) < 2.0);
        CHECK(std::fabs(1200.0 * std::log2(upHz / baseHz) - (-1200.0)) < 2.0);
    }
}

void elementPanSwitch() {
    std::unique_ptr<SoundData> d(new SoundData);
    char err[128];
    Gap g[8];
    CHECK(readText("oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement amp_pan=127\nregion element=0 sample=0\n", *d, err, sizeof err));
    CHECK(notCovered(*d, g, 8) == 0);

    auto measureLR = [](const char* snd, int key) {
        Rig r(snd, constant(48000, 16384), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, key, 1.0f);
        const auto o = r.run(2048);
        return std::pair<float, float>(std::fabs(o[2 * 1024]), std::fabs(o[2 * 1024 + 1]));
    };
    // Default (el_pan_sw=1): amp_pan=127 pans hard right
    const auto [onL, onR] = measureLR(
        "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 amp_pan=127\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", 60);
    CHECK(onR > 0.05f && onL < 0.01f * onR);
    // el_pan_sw=0: ignores amp_pan, pan_random, pan_alternate, pan_scaling -> centred
    const auto [offL, offR] = measureLR(
        "oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement fil_type=18 ampeg_attack=0 amp_pan=127 pan_random=64 pan_alternate=63 pan_scaling=63\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", 84);
    CHECK(offL > 0.05f && std::fabs(offL - offR) < 1e-4f * offL);
    // el_pan_sw=0 still preserves key-bank (region) pan
    const auto [bankL, bankR] = measureLR(
        "oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement fil_type=18 ampeg_attack=0 amp_pan=127\nregion key=0-127 root=60 pan=-100 loop=0-48000 element=0 sample=0\n", 60);
    CHECK(bankL > 0.05f && bankR < 0.01f * bankL);
}

void keyControllerSets() {
    std::unique_ptr<SoundData> d(new SoundData);
    char err[128];
    Gap g[8];

    // 1. Coverage: all 11 AWM2 key controller destinations (1-11) are covered; non-AWM2 (12) and unmeasured curves are reported
    for (int dst = 1; dst <= 11; ++dst) {
        char txt[256];
        std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=%d key_box1_ratio=32\nelement\nregion element=0 sample=0\n", dst);
        CHECK(readText(txt, *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);
    }
    CHECK(readText("oscairn-sampler-sound/0\nsample s\npart key_box1_dst=12 key_box1_ratio=32\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
    CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartKeyBox1Dst);
    CHECK(readText("oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=32 key_box1_bank=1\nelement\nregion element=0 sample=0\n", *d, err, sizeof err));
    CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartKeyBox1Curve);

    auto measureHz = [](const std::vector<float>& o, int from, int to) {
        int first = -1, last = -1, zc = 0;
        for (int f = from; f < to; ++f)
            if (o[2 * (f - 1)] <= 0.0f && o[2 * f] > 0.0f) {
                if (first < 0) first = f;
                last = f;
                ++zc;
            }
        return zc > 2 ? 48000.0 * double(zc - 1) / double(last - first) : 0.0;
    };

    // 2. Part Pitch (dest 1, ratio +16): poly AT 0, 1, 32, 64, 96, 127 -> 0, +16, +512, +1024, +1544, +2048 cents;
    //    channel pressure (setSource 2) must not drive key controller sets
    {
        const char* snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=16\n"
                          "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        const int paVals[6] = {0, 1, 32, 64, 96, 127};
        const double expected[6] = {0.0, 16.0, 512.0, 1024.0, 1544.0, 2048.0};
        Rig r(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.run(1024);
        for (int k = 0; k < 6; ++k) {
            r.core->setKeyPressure(0, 60, float(paVals[k]) / 127.0f);
            const auto o = r.run(8192);
            const double c = 1200.0 * std::log2(measureHz(o, 1024, 7168) / 440.0);
            CHECK(std::fabs(c - expected[k]) < 2.0);
        }
        // Reset poly AT to 0, raise channel pressure to 1.0 -> must stay at 0 cents
        r.core->setKeyPressure(0, 60, 0.0f);
        r.core->setSource(0, 2, 1.0f);
        const auto o = r.run(8192);
        const double c = 1200.0 * std::log2(measureHz(o, 1024, 7168) / 440.0);
        CHECK(std::fabs(c) < 2.0);
    }

    // 3. Bipolar polarity (dest 1, ratio +8, pol=1): -512, 0, +512 cents at 0, 64, 127
    {
        const char* snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=8 key_box1_pol=1\n"
                          "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const int paVals[3] = {0, 64, 127};
        const double expected[3] = {-512.0, 0.0, 512.0};
        for (int k = 0; k < 3; ++k) {
            r.core->setKeyPressure(0, 60, float(paVals[k]) / 127.0f);
            const auto o = r.run(8192);
            const double c = 1200.0 * std::log2(measureHz(o, 1024, 7168) / 440.0);
            CHECK(std::fabs(c - expected[k]) < 2.0);
        }
    }

    // 4. Per-key isolation (notes 60 and 72) + per-element switch (key_box_sw1=0 suppresses element dest 2)
    {
        const char* snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=2 key_box1_ratio=-64\n"
                          "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(snd, constant(48000, 16384), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.core->noteOn(1, 0, 0, 72, 1.0f);
        const auto o0 = r.run(1024);
        const float both = std::fabs(o0[2 * 512]);
        // Mute only key 60 via poly AT -> level drops by half (key 72 untouched)
        r.core->setKeyPressure(0, 60, 1.0f);
        const auto o1 = r.run(1024);
        const float one = std::fabs(o1[2 * 512]);
        CHECK(both > 0.1f && std::fabs(one / both - 0.5f) < 0.02f);
        // Reset on note-on: re-trigger slot 0 on key 60 -> pressure resets to 0, both full again
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o2 = r.run(1024);
        CHECK(std::fabs(std::fabs(o2[2 * 512]) / both - 1.0f) < 0.02f);
    }
    {
        // key_box_sw1=0 suppresses per-element destination (dest 2 Element Level)
        const char* snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=2 key_box1_ratio=-64\n"
                          "element fil_type=18 ampeg_attack=0 key_box_sw1=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(snd, constant(48000, 16384), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o0 = r.run(1024);
        r.core->setKeyPressure(0, 60, 1.0f);
        const auto o1 = r.run(1024);
        CHECK(std::fabs(o0[2 * 512]) > 0.05f && std::fabs(o1[2 * 512] - o0[2 * 512]) < 1e-4f);
    }

    // 5. Element Pan (dest 3), Element Fine Tune (dest 8), Element Cutoff (dest 9), stacking (key_box1 + key_box2 + box1)
    {
        const char* panSnd = "oscairn-sampler-sound/0\nsample s\npart key_box2_dst=3 key_box2_ratio=63\n"
                             "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(panSnd, constant(48000, 16384), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o0 = r.run(1024);
        CHECK(std::fabs(o0[2 * 512] - o0[2 * 512 + 1]) < 1e-4f);
        r.core->setKeyPressure(0, 60, 1.0f);
        const auto o1 = r.run(1024);
        CHECK(std::fabs(o1[2 * 512 + 1]) > 0.05f && std::fabs(o1[2 * 512]) < 0.01f * std::fabs(o1[2 * 512 + 1]));
    }
    {
        // Stacking: key_box1 (dest 8, +32 -> +50c) + key_box3 (dest 8, +32 -> +50c) = +100c at full pressure
        // (box1_dst=68 on mod wheel +16 adds +25c -> +125c clamped to +100c span)
        const char* fineSnd = "oscairn-sampler-sound/0\nsample s\n"
                              "part key_box1_dst=8 key_box1_ratio=32 key_box3_dst=8 key_box3_ratio=32\n"
                              "element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(fineSnd, sine(48000, 440.0, 48000.0, 16384.0), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        r.core->setKeyPressure(0, 60, 1.0f);
        const auto o = r.run(8192);
        const double c = 1200.0 * std::log2(measureHz(o, 1024, 7168) / 440.0);
        CHECK(std::fabs(c - 100.0) < 2.0);
    }
    {
        // Element Cutoff (dest 9, ratio -64) attenuates a 4 kHz sine through LPF24 when pressed
        const char* cutSnd = "oscairn-sampler-sound/0\nsample s\npart key_box4_dst=9 key_box4_ratio=-64\n"
                             "element fil_type=0 fil_cutoff=1023 fil_resonance=0 ampeg_attack=0\n"
                             "region key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        Rig r(cutSnd, sine(48000, 4000.0, 48000.0, 16384.0), 48000.f, 48000);
        r.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o0 = r.run(4096);
        float p0 = 0, p1 = 0;
        for (int f = 2048; f < 4096; ++f) p0 = std::max(p0, std::fabs(o0[2 * f]));
        r.core->setKeyPressure(0, 60, 1.0f);
        const auto o1 = r.run(4096);
        for (int f = 2048; f < 4096; ++f) p1 = std::max(p1, std::fabs(o1[2 * f]));
        CHECK(p0 > 0.05f && p1 < 0.05f * p0);
    }
}

void pegFegTimeBoxDests() {
    // 1. Mapping and spans for PEG time destinations (70-74) and FEG hold time (80)
    CHECK(laws::boxDest(70) == laws::BoxPegHold && laws::kBoxSpan[laws::BoxPegHold] == 128);
    CHECK(laws::boxDest(71) == laws::BoxPegAttack && laws::kBoxSpan[laws::BoxPegAttack] == 128);
    CHECK(laws::boxDest(72) == laws::BoxPegDecay1 && laws::kBoxSpan[laws::BoxPegDecay1] == 128);
    CHECK(laws::boxDest(73) == laws::BoxPegDecay2 && laws::kBoxSpan[laws::BoxPegDecay2] == 128);
    CHECK(laws::boxDest(74) == laws::BoxPegRelease && laws::kBoxSpan[laws::BoxPegRelease] == 128);
    CHECK(laws::boxDest(80) == laws::BoxFegHold && laws::kBoxSpan[laws::BoxFegHold] == 128);

    // 2. Coverage: 70-74 and 80 clear notCovered(); host-owned VCM Rotary (377-392) and
    //    host-owned Part LFO insertion effect destinations (0, 32, 41) remain reported;
    //    all 6 synth-internal Part LFO destinations (64-69) clear notCovered() on slots 1-3.
    std::unique_ptr<SoundData> d(new SoundData);
    char err[128];
    Gap g[8];
    for (int dst : {70, 71, 72, 73, 74, 80}) {
        char txt[256];
        std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart box1_dst=%d box1_ratio=32\nelement\nregion element=0 sample=0\n", dst);
        CHECK(readText(txt, *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 0);
    }
    for (int dst : {377, 378, 379, 381, 392}) {
        char txt[256];
        std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart box1_dst=%d box1_ratio=32\nelement\nregion element=0 sample=0\n", dst);
        CHECK(readText(txt, *d, err, sizeof err));
        CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartBox1Dst);
    }
    for (int slot = 1; slot <= 3; ++slot) {
        for (int dst = 64; dst <= 69; ++dst) {
            char txt[256];
            std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart plfo_dst%d=%d plfo_depth%d=32\nelement\nregion element=0 sample=0\n", slot, dst, slot);
            CHECK(readText(txt, *d, err, sizeof err));
            CHECK(notCovered(*d, g, 8) == 0);
        }
        for (int dst : {0, 32, 41}) {
            char txt[256];
            std::snprintf(txt, sizeof txt, "oscairn-sampler-sound/0\nsample s\npart plfo_dst%d=%d plfo_depth%d=32\nelement\nregion element=0 sample=0\n", slot, dst, slot);
            CHECK(readText(txt, *d, err, sizeof err));
            CHECK(notCovered(*d, g, 8) == 1 && g[0].part && g[0].param == PartLfoDst1 + 2 * (slot - 1));
        }
    }

    auto maxDiff = [](const std::vector<float>& a, const std::vector<float>& b) {
        float m = 0;
        for (size_t i = 0; i < std::min(a.size(), b.size()); ++i) m = std::max(m, std::fabs(a[i] - b[i]));
        return m;
    };

    // 3. Playback equivalence: each note-on PEG time box (70-73) at base 32, ratio +32, wheel 64 (+32 -> 64)
    //    matches static 64 sample-for-sample and differs from static 32.
    const auto tone = sine(48000, 440.0, 48000.0, 16384.0);
    struct PegCase { int dst; const char* param; const char* rest; };
    const PegCase pegCases[] = {
        {70, "pitcheg_hold", "pitcheg_attack=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=192 pitcheg_attack_level=128 pitcheg_decay1_level=128 pitcheg_decay2_level=128 pitcheg_release_level=128"},
        {71, "pitcheg_attack", "pitcheg_hold=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=128 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=192 pitcheg_release_level=192"},
        {72, "pitcheg_decay1", "pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=128 pitcheg_attack_level=192 pitcheg_decay1_level=128 pitcheg_decay2_level=128 pitcheg_release_level=128"},
        {73, "pitcheg_decay2", "pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay1=0 pitcheg_release=0 pitcheg_hold_level=192 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=128 pitcheg_release_level=128"},
    };
    for (const auto& c : pegCases) {
        char s32[512], s64[512], bx[512];
        std::snprintf(s32, sizeof s32, "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 %s=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", c.param, c.rest);
        std::snprintf(s64, sizeof s64, "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 %s=64 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", c.param, c.rest);
        std::snprintf(bx, sizeof bx, "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=%d box1_ratio=32\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 %s=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", c.dst, c.param, c.rest);
        Rig r32(s32, tone, 48000.f, 48000), r64(s64, tone, 48000.f, 48000), rbx(bx, tone, 48000.f, 48000);
        rbx.core->setModWheel(0, 64.0f / 127.0f);
        r32.core->noteOn(0, 0, 0, 60, 1.0f);
        r64.core->noteOn(0, 0, 0, 60, 1.0f);
        rbx.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o32 = r32.run(16384), o64 = r64.run(16384), obx = rbx.run(16384);
        CHECK(maxDiff(obx, o64) < 1e-6f);
        CHECK(maxDiff(obx, o32) > 0.05f);
    }

    // 4. Destination 74 (PEG Release Time): read at note-off (wheel moved from 0 to 64 while note holds -> matches static 64)
    {
        const char* rest = "pitcheg_depth=32 pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_hold_level=192 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=192 pitcheg_release_level=128";
        char s32[512], s64[512], bx[512];
        std::snprintf(s32, sizeof s32, "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        std::snprintf(s64, sizeof s64, "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=64 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        std::snprintf(bx, sizeof bx, "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=74 box1_ratio=32\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        Rig r32(s32, tone, 48000.f, 48000), r64(s64, tone, 48000.f, 48000), rbx(bx, tone, 48000.f, 48000);
        rbx.core->setModWheel(0, 0.0f);  // wheel at 0 on note-on
        r32.core->noteOn(0, 0, 0, 60, 1.0f);
        r64.core->noteOn(0, 0, 0, 60, 1.0f);
        rbx.core->noteOn(0, 0, 0, 60, 1.0f);
        r32.run(2048); r64.run(2048); rbx.run(2048);
        rbx.core->setModWheel(0, 64.0f / 127.0f);  // raise wheel before note-off
        r32.core->noteOff(0); r64.core->noteOff(0); rbx.core->noteOff(0);
        const auto o32 = r32.run(16384), o64 = r64.run(16384), obx = rbx.run(16384);
        CHECK(maxDiff(obx, o64) < 1e-6f);
        CHECK(maxDiff(obx, o32) > 0.05f);
    }

    // 5. Destination 80 (FEG Hold Time): base 32, ratio +32, wheel 64 (+32 -> 64) matches static 64
    {
        std::vector<int16_t> saw(48000);
        for (int i = 0; i < 48000; ++i) saw[i] = int16_t((((i * 220) % 48000) / 24000.0 - 1.0) * 16384.0);
        const char* rest = "fil_type=0 fil_cutoff=200 fil_resonance=0 fileg_depth=63 fileg_attack=0 fileg_decay1=0 fileg_decay2=0 fileg_release=0 fileg_hold_level=255 fileg_attack_level=0 fileg_decay1_level=0 fileg_decay2_level=0 fileg_release_level=0";
        char s32[512], s64[512], bx[512];
        std::snprintf(s32, sizeof s32, "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 fileg_hold=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        std::snprintf(s64, sizeof s64, "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 fileg_hold=64 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        std::snprintf(bx, sizeof bx, "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=80 box1_ratio=32\nelement ampeg_attack=0 fileg_hold=32 %s\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n", rest);
        Rig r32(s32, saw, 48000.f, 48000), r64(s64, saw, 48000.f, 48000), rbx(bx, saw, 48000.f, 48000);
        rbx.core->setModWheel(0, 64.0f / 127.0f);
        r32.core->noteOn(0, 0, 0, 60, 1.0f);
        r64.core->noteOn(0, 0, 0, 60, 1.0f);
        rbx.core->noteOn(0, 0, 0, 60, 1.0f);
        const auto o32 = r32.run(16384), o64 = r64.run(16384), obx = rbx.run(16384);
        CHECK(maxDiff(obx, o64) < 1e-6f);
        CHECK(maxDiff(obx, o32) > 0.01f);
    }
}

int main() {
    struct { const char* name; void (*fn)(); } tests[] = {
        {"sound_format", soundFormat}, {"coverage", coverage}, {"coverage_table", coverageTable}, {"sound_parameters_doc", soundParametersDoc}, {"part_velocity", partVelocity}, {"element_number", elementNumber}, {"filter_type_21", filterType21}, {"law_values", lawValues}, {"attack_shape", attackShape},
        {"release_shape", releaseShape}, {"quiet_end", quietEnd}, {"starts_and_splits", startsAndSplits}, {"loops", loops}, {"stereo_and_rates", stereoAndRates},
        {"pan_laws", panLaws}, {"filter_types_4_5", filterTypes45}, {"filter_types", filterTypes}, {"element_eq", elementEq},
        {"kernel_by_transposition", kernelByTransposition}, {"key_off_elements", keyOffElements}, {"half_damper", halfDamper},
        {"element_lfo", elementLfo}, {"moving_pitch_envelope", movingPitchEnvelope}, {"level_scaling_and_velocity", levelScalingAndVelocity}, {"release_mid_block", releaseMidBlock},
        {"equal_level_segments", equalLevelSegments}, {"controller_boxes", controllerBoxes}, {"motion_lane_sources", motionLaneSources}, {"box_source_2_pressure", boxSource2Pressure}, {"box_curves", boxCurves},{"one_shot_ends", oneShotEnds}, {"no_cut_at_the_end", noCutAtTheEnd}, {"pitch_key_follow", pitchKeyFollow},
        {"part_lfo", partLfo}, {"part_lfo_tempo_sync", partLfoTempoSync},
        {"element_selection", elementSelection}, {"overlapping_key_banks", overlappingKeyBanks}, {"mono_mode", monoMode}, {"key_on_delay", keyOnDelay}, {"part_offsets", partOffsets}, {"resonance_velocity", resonanceVelocity}, {"pitch_velocity", pitchVelocity}, {"random_pitch", randomPitch}, {"velocity_cross_fade", velocityCrossFade}, {"random_pan", randomPan}, {"alternate_pan", alternatePan}, {"portamento", portamento},
        {"streaming", streaming}, {"single_retrigger", singleRetrigger}, {"drum_kit", drumKit}, {"drum_kit_playback", drumKitPlayback},
        {"skipped_notes", skippedNotes}, {"batch1_laws", batch1Laws}, {"batch2_filters", batch2Filters}, {"batch2_mod", batch2Mod}, {"sweep_mod_and_boxes", sweepModAndBoxes}, {"issue90_small_gaps", issue90SmallGaps},
        {"element_pan_switch", elementPanSwitch}, {"key_controller_sets", keyControllerSets}, {"peg_feg_time_box_dests", pegFegTimeBoxDests},
    };
    for (auto& t : tests) {
        const int before = failures;
        t.fn();
        std::printf("%s %s\n", failures == before ? "ok  " : "FAIL", t.name);
    }
    std::printf("%d failed checks\n", failures);
    return failures ? 1 : 0;
}
