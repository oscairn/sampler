// SPDX-License-Identifier: AGPL-3.0-or-later
// The DSP model configuration: plain data with no heap, OS or plugin API dependencies.
// A model file (src/model.cpp) populates a ModelConfig; omitted fields keep Neutral's defaults,
// which match the engine's built-in laws bit for bit. Each note latches its sound's ModelConfig
// at note-on so sounding notes keep the model they started with.
#pragma once
#include <cmath>

#include "laws.h"
#include "measured.h"

namespace pcm {

inline constexpr const char* kModelFormat = "org.oscairn.sampler.model";
inline constexpr const char* kModelFolderSuffix = ".osampler-model";
inline constexpr const char* kModelDocName = "model.json";
inline constexpr const char* kModelPickerId = "model";
inline constexpr int kModelVersion = 1;
inline constexpr const char* kBuiltInModelId = "org.oscairn.sampler.oscairn";
inline constexpr const char* kBuiltInModelName = "Oscairn";
inline constexpr const char* kNeutralModelId = "org.oscairn.sampler.neutral";
inline constexpr const char* kNeutralModelName = "Neutral";

struct ModelConfig {
    float outputGainDb = 0.0f;                                          // -24..24 dB
    bool inverted = false;                                              // polarity: normal (false) or inverted (true)
    float thruElementDb = float(laws::kThruElementDb);                  // -24..0 dB (elements 2+ with filter thru)
    float ampFloorDb = float(laws::kFloorDb);                           // -120..-40 dB
    float releaseEndDb = float(laws::kReleaseEndDb);                    // -120..-40 dB
    float singleRetriggerSecondsPer60dB = float(laws::kSingleRetriggerSecondsPer60dB);  // 0.001..1.0 s
    float attackScale = 1.0f;                                           // 0.1..10.0
    float decayScale = 1.0f;                                            // 0.1..10.0
    float releaseScale = 1.0f;                                          // 0.1..10.0
    float filterTopHz = float(laws::kTopHz);                            // 1000..9000 Hz
    float cutoffOffsetCents = 0.0f;                                     // -2400..2400 cents
    float resonanceScale = 1.0f;                                        // 0.25..4.0
    float elfoHz = float(laws::kLfoHz);                                 // 0.1..50.0 Hz
    float partLfoLagSeconds = float(laws::kPartLfoLag);                 // 0.0..0.5 s
    float glideTickSeconds = float(laws::kGlideTick);                   // 0.001..0.1 s

    // Derived linear gain with polarity applied; Neutral (0 dB, normal) is exact 1.0f.
    float outputGain() const noexcept {
        const float g = outputGainDb == 0.0f ? 1.0f : std::pow(10.0f, outputGainDb / 20.0f);
        return inverted ? -g : g;
    }

    static constexpr ModelConfig neutral() noexcept { return ModelConfig{}; }
};

}  // namespace pcm
