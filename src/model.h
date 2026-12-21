// SPDX-License-Identifier: AGPL-3.0-or-later
// Library-item model reader and discovery (RFC 0052; docs/models.md, docs/model.schema.json).
//
// Each model is a managed library item folder (<Name>.osampler-model/model.json) holding one JSON
// object of format "org.oscairn.sampler.model", version 1. Untrusted input is strictly validated:
// format, version, info, unknown fields, types, string lengths/characters, and numeric ranges are
// all checked before the engine sees the data. Any omitted DSP field takes Oscairn's default.
#pragma once
#include <cstddef>
#include <string>
#include <vector>

#include "../core/model.h"

namespace pcmshell {

inline constexpr size_t kMaxModels = 64;
inline constexpr size_t kMaxModelFileBytes = 1 << 20;  // 1 MiB

struct ModelEntry {
    std::string id;
    std::string name;
    std::string sha256;  // 64 lowercase hex digits when provided by oscairn.assets/draft-5, else empty
    std::string path;    // empty for the built-in Oscairn model
    pcm::ModelConfig config{};

    static ModelEntry oscairn() {
        return {pcm::kBuiltInModelId, pcm::kBuiltInModelName, {}, {}, pcm::ModelConfig::neutral()};
    }
};

// True iff id is 1..64 bytes of ASCII letters, digits, '.', '-', '_'.
bool isValidModelId(const std::string& id);

// True iff s is 64 lowercase hex digits.
bool isSha256Hex(const std::string& s);

// True iff token names the built-in Oscairn model (including legacy "0", "neutral",
// "org.oscairn.sampler.neutral", "oscairn", "org.oscairn.sampler.oscairn").
bool isBuiltInModelToken(const std::string& token);

// Parse and strictly validate one org.oscairn.sampler.model v1 JSON document. On failure returns
// false and writes a human-readable reason to `error`.
bool parseModelJson(const std::string& text, ModelEntry& out, std::string& error);

// Read and strictly validate the model file at `path`.
bool readModelFile(const std::string& path, ModelEntry& out, std::string& error);

// Discover models from `folders` (fallback when the host does not provide oscairn.assets/draft-5):
// Oscairn at index 0, followed by valid <Name>.osampler-model/model.json items sorted by id
// ascending (at most kMaxModels total). Duplicate ids keep the first folder's entry; refused items
// and duplicates append reasons to `refused`.
std::vector<ModelEntry> discoverModels(const std::vector<std::string>& folders, std::vector<std::string>& refused);

}  // namespace pcmshell
