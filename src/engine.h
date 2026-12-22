// SPDX-License-Identifier: AGPL-3.0-or-later
// The interface between the plugin shell (plugin.cpp: CLAP, sound contexts, voice budget, note
// lifetime, state, sample assets) and the DSP core. The core implements Engine; the shell never
// looks inside it.
//
// Voices are slots 0..kVoices-1, one note each (a note plays every region of its sound it hits).
// The shell owns the slot assignment: it picks a free slot (or frees one) and starts the note
// there, so a slot is one note's voice and the shell's record of the note has the same index. The
// core ends a voice by itself when its release finishes (voice(i).sounding turns false); the shell
// then ends the note.
//
// Threads: audio thread = process(); "main" = any other. Nothing the audio thread calls may
// allocate, lock or block.
#pragma once
#include <atomic>
#include <cstdint>
#include <memory>
#include <string>
#include <vector>

#include <oscairn-clap/assets.h>

#include "../core/pcore.h"
#include "loader.h"

namespace pcmshell {

constexpr uint32_t kVoices = pcm::kMaxVoices;  // the pool: the most notes the core can sound at once
constexpr uint32_t kContexts = 8;              // sound contexts (slot 0 is the default sound)
constexpr uint32_t kPorts = kContexts + 1;     // stereo output ports: main and a sound bus for each sound

// The parameters, per sound (docs/parameters.md). level: linear, 1 = the sound's own level; polyphony: the most voices
// this sound may keep (1..kVoices); the knobs, ribbon and switches: the part's own controller box sources, 0..1 (a
// knob starts at the sound's stored value); from kDest0: the box destinations the core moves, an offset in the
// destination's raw steps (cents for the tunings) added to its boxes, modulatable; bus: the output port the sound plays
// on (0 main, n sound bus n); from kElement1: element n's level (an offset, in the element level destination's raw steps, added
// to kDestLevel and the boxes). Ids are stable: new ones go last (the instance's read-only parameter has id kBus + 1, so the
// element levels' ids are their indices + 1: paramId).
enum Param : uint32_t { kLevel, kPan, kPolyphony, kKnob1, kKnob8 = kKnob1 + 7, kRibbon, kSwitch1, kSwitch2,
                        kDest0, kDestCutoff = kDest0, kDestResonance, kDestLevel, kDestCoarse, kDestFine, kDestHpf, kDestFegDepth, kDestElfoPitch, kDestElfoAmp, kDestAttack, kDestRelease,
                        kBus, kElement1, kElementLast = kElement1 + pcm::kElementLevels - 1,
                        // appended (issue #8, then #61): the filter envelope's attack and decay 1 times, the amplitude
                        // envelope's decay 1 and decay 2 times and the filter envelope's decay 2 and release times, ids
                        // past the element levels; kDestLast covers them, so the destination range is not one span
                        kDestFegAttack, kDestFegDecay1, kDestAegDecay1, kDestAegDecay2, kDestFegDecay2, kDestFegRelease,
                        kDestLast = kDestFegRelease,
                        // appended (issue #16): part-level cutoff and amplitude envelope offsets (-64..+63), ids 66-70
                        // (id 65 is pinned to kModelId); saved as optional trailing key=value tokens in state/contexts 6
                        kPartCutoff, kPartAegAttack, kPartAegDecay, kPartAegSustain, kPartAegRelease,
                        kPartOffsetLast = kPartAegRelease,
                        // appended (issue #85): the motion sequence lanes 1-4 as box sources, ids 71-74; not saved: a
                        // signal the host makes, 0 while a lane is off
                        kMotion1, kMotion4 = kMotion1 + 3,
                        kParamCount };
inline constexpr uint32_t kShedsId = kBus + 1;  // the instance's read-only parameter: late stream sheds (not a sound's value)
inline constexpr uint32_t kModelId = 65;        // dynamic stepped model selector (0 = Neutral, 1..N-1 = loaded models); pinned
inline constexpr uint32_t kSavedParamCount6 = kPartCutoff;  // 64 positional values in state 6 / contexts/6
inline constexpr uint32_t kLastParamId = kParamCount + 1;   // highest valid CLAP parameter id (74)
inline constexpr uint32_t paramId(uint32_t index) {
    if (index > kBus) ++index;
    if (index >= kModelId) ++index;
    return index;
}
inline constexpr uint32_t paramIndex(uint32_t id) {  // id != kShedsId && id != kModelId
    if (id > kModelId) --id;
    if (id > kShedsId) --id;
    return id;
}
// The box destinations among the parameters: one span (kDest0..kDestRelease) and the six appended past the element
// levels (issues #8 and #61). The offset index is the BoxDest order (core/measured.h): the first span's 0..10, then the
// part LFO's slot 1 depth (11, not a parameter), then the appended six (12..17).
inline constexpr bool isDest(uint32_t p) { return (p >= kDest0 && p <= kDestRelease) || (p >= kDestFegAttack && p <= kDestLast); }
inline constexpr uint32_t destIndex(uint32_t p) { return p >= kDestFegAttack ? p - kDestFegAttack + (kDestRelease - kDest0 + 2) : p - kDest0; }
inline constexpr uint32_t kDestCount = destIndex(kDestLast) + 1;  // the destinations' offsets (the BoxDest count, the last offset index + 1)
struct ParamInfo { const char* name; const char* key; double min, max, def; bool stepped; };
inline constexpr double kKnobDefault = 512.0 / 1023;  // the reference's default knob value
inline constexpr ParamInfo kParams[kParamCount] = {
    {"Level", "level", 0, 1, 1, false}, {"Pan", "pan", -1, 1, 0, false}, {"Polyphony Limit", "polyphony", 1, kVoices, kVoices, true},
    {"Knob 1", "knob1", 0, 1, kKnobDefault, false}, {"Knob 2", "knob2", 0, 1, kKnobDefault, false},
    {"Knob 3", "knob3", 0, 1, kKnobDefault, false}, {"Knob 4", "knob4", 0, 1, kKnobDefault, false},
    {"Knob 5", "knob5", 0, 1, kKnobDefault, false}, {"Knob 6", "knob6", 0, 1, kKnobDefault, false},
    {"Knob 7", "knob7", 0, 1, kKnobDefault, false}, {"Knob 8", "knob8", 0, 1, kKnobDefault, false},
    {"Ribbon", "ribbon", 0, 1, 0, false}, {"Switch 1", "switch1", 0, 1, 0, true}, {"Switch 2", "switch2", 0, 1, 0, true},
    {"Cutoff", "cutoff", -1024, 1024, 0, false}, {"Resonance", "resonance", -128, 128, 0, false},
    {"Element Level", "element_level", -128, 128, 0, false}, {"Coarse Tune", "coarse", -2400, 2400, 0, false},
    {"Fine Tune", "fine", -100, 100, 0, false}, {"High-Pass Cutoff", "hpf_cutoff", -1024, 1024, 0, false},
    {"Filter EG Depth", "feg_depth", -64, 64, 0, false},
    {"Element LFO Pitch Depth", "elfo_pitch_mod", -8192, 8192, 0, false}, {"Element LFO Amp Depth", "elfo_amp_mod", -8192, 8192, 0, false},
    {"AEG Attack", "attack", -128, 128, 0, false}, {"AEG Release", "release", -128, 128, 0, false},
    {"Output Bus", "bus", 0, kContexts, 0, true},
#define ELEMENT_LEVEL(n) {"Element " #n " Level", "element" #n "_level", -128, 128, 0, false}
    ELEMENT_LEVEL(1), ELEMENT_LEVEL(2), ELEMENT_LEVEL(3), ELEMENT_LEVEL(4), ELEMENT_LEVEL(5), ELEMENT_LEVEL(6), ELEMENT_LEVEL(7), ELEMENT_LEVEL(8),
    ELEMENT_LEVEL(9), ELEMENT_LEVEL(10), ELEMENT_LEVEL(11), ELEMENT_LEVEL(12), ELEMENT_LEVEL(13), ELEMENT_LEVEL(14), ELEMENT_LEVEL(15), ELEMENT_LEVEL(16),
    ELEMENT_LEVEL(17), ELEMENT_LEVEL(18), ELEMENT_LEVEL(19), ELEMENT_LEVEL(20), ELEMENT_LEVEL(21), ELEMENT_LEVEL(22), ELEMENT_LEVEL(23), ELEMENT_LEVEL(24),
    ELEMENT_LEVEL(25), ELEMENT_LEVEL(26), ELEMENT_LEVEL(27), ELEMENT_LEVEL(28), ELEMENT_LEVEL(29), ELEMENT_LEVEL(30), ELEMENT_LEVEL(31), ELEMENT_LEVEL(32),
    {"FEG Attack", "feg_attack", -128, 128, 0, false}, {"FEG Decay 1", "feg_decay1", -128, 128, 0, false},
    // the envelope times (issue #61): raw index steps (core/measured.cpp cases 76, 77, 83 and 84), +-128 the parameter range
    {"AEG Decay 1", "aeg_decay1", -128, 128, 0, false}, {"AEG Decay 2", "aeg_decay2", -128, 128, 0, false},
    {"FEG Decay 2", "feg_decay2", -128, 128, 0, false}, {"FEG Release", "feg_release", -128, 128, 0, false},
    // part offsets (issue #16): -64..+63 in the sound format's units (cutoff: 8 steps/unit; AEG: 2 steps/unit)
    {"Part Cutoff", "part_cutoff", -64, 63, 0, true},
    {"Part AEG Attack", "part_aeg_attack", -64, 63, 0, true},
    {"Part AEG Decay", "part_aeg_decay", -64, 63, 0, true},
    {"Part AEG Sustain", "part_aeg_sustain", -64, 63, 0, true},
    {"Part AEG Release", "part_aeg_release", -64, 63, 0, true},
    {"Motion Lane 1", "motion1", 0, 1, 0, false}, {"Motion Lane 2", "motion2", 0, 1, 0, false},
    {"Motion Lane 3", "motion3", 0, 1, 0, false}, {"Motion Lane 4", "motion4", 0, 1, 0, false}};
#undef ELEMENT_LEVEL

// A float that can be copied (a Patch is copied) and read by one thread while another writes it.
struct Cell {
    std::atomic<float> v{0};
    Cell() = default;
    Cell(const Cell& o) : v(o.v.load(std::memory_order_relaxed)) {}
    Cell& operator=(const Cell& o) { set(o.get()); return *this; }
    float get() const { return v.load(std::memory_order_relaxed); }
    void set(float x) { v.store(x, std::memory_order_relaxed); }
};

// A sound as the shell holds it: its blob (sound format v1), where its sample paths resolve from (a
// base asset reference), the parsed form, its samples as loaded from packs and the compiled sound.
// Immutable once built; shared by the patches and the engine's staged copies. The main thread builds
// and frees it.
struct Sound {
    std::vector<uint8_t> blob;
    std::string library, path;                         // the base: a sample path is <library>/<path>/<reference>
    std::unique_ptr<pcm::SoundData> data;
    std::unique_ptr<pcm::SoundData> expanded;          // with its waveforms expanded into regions (none: data plays)
    std::shared_ptr<const Samples> samples;
    std::unique_ptr<pcm::Compiled> compiled;
};

struct CellU32 {
    std::atomic<uint32_t> v{0};
    CellU32() = default;
    CellU32(const CellU32& o) : v(o.v.load(std::memory_order_relaxed)) {}
    CellU32& operator=(const CellU32& o) { set(o.get()); return *this; }
    uint32_t get() const { return v.load(std::memory_order_relaxed); }
    void set(uint32_t x) { v.store(x, std::memory_order_relaxed); }
};

// One sound's values, as the shell holds, saves and loads them: the shell's parameters, its model and the sound.
struct Patch {
    Cell p[kParamCount];
    CellU32 modelIndex;                  // runtime index into Plugin::models (0 = Oscairn)
    std::string modelId;                 // empty for the built-in Oscairn model
    std::string modelSha256;             // 64 lowercase hex digits when known, else empty
    pcm::ModelConfig model{};            // resolved model config for loadPatch / setModel
    std::shared_ptr<const Sound> sound;  // none: plays nothing
    Patch() { for (uint32_t i = 0; i < kParamCount; ++i) p[i].set(float(kParams[i].def)); }
};

struct VoiceInfo {
    bool sounding = false;   // false: the slot is free (never started, ended, killed or faded out)
    bool releasing = false;  // in its release, or fading out after choke()
    float level = 0;         // linear, 1 at full: envelope and volume; not the sound's level
    uint64_t age = 0;        // frames since noteOn
};

struct EngineMemory { uint64_t shared, perContext; };  // bytes, for oscairn.memory
// A sound's estimated cost before any note sounds (for oscairn.voice-budget): one voice for a block of
// maxBlock frames, and the engine with no voice sounding, in microseconds on the device.
struct SoundCost { double voiceMicros, restMicros; };

class Engine {
public:
    virtual ~Engine() = default;
    // Main thread, before processing. May allocate; drops every voice.
    virtual void prepare(double sampleRate, uint32_t maxBlock) = 0;
    virtual EngineMemory memory(double sampleRate, uint32_t maxBlock) const = 0;
    // Main thread, also while processing: the sound for `context` (kContexts slots), which the
    // audio thread will not use before the shell publishes it. May allocate.
    virtual void loadPatch(uint32_t context, const Patch&) = 0;
    // Main thread, also while processing: let go of every sound held for a discarded `context`, the installed one
    // only once the audio thread has moved off it. False: call again after the next processed block.
    virtual bool drop(uint32_t context) = 0;

    // Audio thread from here on.
    virtual void setTempo(double bpm) = 0;  // the host's tempo, in beats a minute (the tempo-synced part LFOs)
    virtual bool keySounds(uint32_t context, int16_t key, double velocity) = 0;  // velocity 0..1
    virtual bool multiKeys(uint32_t context) = 0;  // key assign multi: a note leaves the sound's earlier ones on its key sounding
    virtual void noteOn(uint32_t voice, uint32_t context, int16_t channel, int16_t key, double velocity) = 0;
    virtual void noteOff(uint32_t voice) = 0;                       // enter the release
    virtual void keyUp(uint32_t voice) = 0;                         // the key is up, the sustain pedal holds the note
    virtual void setSustain(int16_t channel, double value) = 0;     // the sustain pedal, 0..1
    virtual void choke(uint32_t voice, uint32_t fadeFrames) = 0;    // fade out over fadeFrames (the give-up), then free
    virtual uint32_t chokeRelease(uint32_t voice) = 0;  // key assign single's re-struck key: the measured dB fade, returns its frames
    virtual void kill(uint32_t voice) = 0;                          // free the slot now; no-op if free
    virtual void setVolume(uint32_t voice, double gain) = 0;        // the note's volume expression, linear 0..4
    virtual void setParam(uint32_t context, Param, double value) = 0;
    virtual void setModel(uint32_t context, const pcm::ModelConfig& m) = 0;
    // A destination's modulation (kDest0..kDestLast), in its raw steps: added to the parameter's value, never saved
    virtual void modParam(uint32_t context, Param, double amount) = 0;
    virtual void setPitchBend(int16_t channel, double value) = 0;   // -1..1 of the sound's range
    virtual void setModWheel(int16_t channel, double value) = 0;    // 0..1
    virtual void setSource(int16_t channel, int source, double value) = 0;  // a box source, 0..1: 2 pressure, 3 CC 11, 7 CC 2
    virtual void setKeyPressure(int16_t channel, int16_t key, double value) = 0;
    virtual void setVoicePressure(uint32_t voice, double value) = 0;
    // Adds the sound of every voice of every context into left/right; `from` is the frame of the
    // host's block the segment starts at (control steps keep to the block's grid).
    // left[k], right[k]: output bus k, pcm::kOutputs of them (the same buffers as bus 0 when that port is absent:
    // everything sums there); each context plays on the bus route() gave it.
    virtual void render(float* const* left, float* const* right, uint32_t frames, uint32_t from) = 0;
    // Audio thread, at the end of every host block: posts the I/O thread's wake once if a stream changed while the
    // block rendered (pcm::Core::takeStreamWake; src/streamer.h's wakeStreams).
    virtual void endBlock() = 0;
    // A context's output bus, and whether its sound's elements may split off to buses 1 and 2 (pcm::Core::route)
    virtual void route(uint32_t context, uint32_t bus, bool elements) = 0;
    virtual uint32_t voiceCount() const = 0;                        // voices sounding, fading ones included
    // Nothing sounds, fades or waits to start: a block rendered now makes no sound and changes nothing but the clock.
    virtual bool idle() const = 0;
    virtual void advance(uint64_t frames) = 0;                      // the clock moves on without rendering (skipped blocks)
    virtual VoiceInfo voice(uint32_t voice) const = 0;
    virtual pcm::VoiceOutput output(uint32_t voice) const = 0;  // its gain at the output and its layers (pcm::Core::output)
    virtual SoundCost cost(uint32_t context) const = 0;              // any thread
    virtual uint64_t streamSheds() const = 0;                       // element voices shed for want of streamed audio; any thread
    virtual uint64_t skippedNotes() const = 0;                      // notes and layers refused because a limit is full; any thread
    virtual void reset() = 0;                                       // every voice off now, controllers to rest
    // Measurement only (main thread, before processing): Hermite instead of the 20-tap kernel.
    virtual void setHermite(bool on) = 0;
    // CLAP's render mode (main thread): offline, voices wait for their streams instead of being shed.
    virtual void setOffline(bool on) = 0;
};

std::unique_ptr<Engine> makeEngine();  // the core's factory

}  // namespace pcmshell
