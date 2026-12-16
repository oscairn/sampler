// SPDX-License-Identifier: AGPL-3.0-or-later
// Asset-based model reader and discovery (docs/models.md, docs/model.schema.json).
//
// A model file is one JSON object of kind "org.oscairn.sampler/model", version 1.
// Untrusted input is strictly validated: kind, version, unknown fields, types, string
// lengths/characters, and numeric ranges are all checked before the engine sees the data.
// Any omitted DSP field takes Neutral's default.
#pragma once
#include <cstddef>
#include <string>
#include <vector>

#include "../core/model.h"

namespace pcmshell {

inline constexpr size_t kMaxModels = 64;
inline constexpr size_t kMaxModelFileBytes = 1 << 20;  // 1 MiB

// Asset library ids queried through oscairn.assets library_root (shipped first, then user).
inline constexpr const char* kModelsLibraryId = "org.oscairn.sampler.models";
inline constexpr const char* kModelsLibraryMinVersion = "1.0.0";
inline constexpr const char* kUserModelsLibraryId = "org.oscairn.sampler.user-models";

struct ModelEntry {
    std::string id;
    std::string name;
    std::string path;  // empty for the built-in Neutral model
    pcm::ModelConfig config{};

    static ModelEntry neutral() {
        return {pcm::kNeutralModelId, pcm::kNeutralModelName, {}, pcm::ModelConfig::neutral()};
    }
};

// True iff id is 1..128 bytes of ASCII letters, digits, '.', '-', '_'.
bool isValidModelId(const std::string& id);

// Parse and strictly validate one model JSON document. On failure returns false and writes
// a human-readable reason to `error`.
bool parseModelJson(const std::string& text, ModelEntry& out, std::string& error);

// Read and strictly validate the model file at `path`.
bool readModelFile(const std::string& path, ModelEntry& out, std::string& error);

// Discover models from `folders`: Neutral at index 0, followed by valid *.json models
// sorted by id ascending (at most kMaxModels total). Duplicate ids keep the first folder's
// entry; refused files and duplicates append reasons to `refused`.
std::vector<ModelEntry> discoverModels(const std::vector<std::string>& folders, std::vector<std::string>& refused);

}  // namespace pcmshell
