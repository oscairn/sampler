// SPDX-License-Identifier: AGPL-3.0-or-later
#include "model.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <locale>
#include <map>
#include <sstream>

namespace pcmshell {
namespace {

struct JsonValue {
    enum Type { Null, Bool, Number, String, Array, Object } type = Null;
    bool b = false;
    double n = 0.0;
    bool isInt = false;
    std::string s;
    std::vector<JsonValue> arr;
    std::map<std::string, JsonValue> obj;
};

class JsonParser {
public:
    explicit JsonParser(const std::string& in) : s_(in) {}

    bool parse(JsonValue& out, std::string& err) {
        skipWs();
        if (!parseValue(out, err, 0)) return false;
        skipWs();
        if (i_ != s_.size()) {
            err = "trailing characters after JSON value";
            return false;
        }
        return true;
    }

private:
    static constexpr int kMaxDepth = 32;
    const std::string& s_;
    size_t i_ = 0;

    void skipWs() {
        while (i_ < s_.size() && (s_[i_] == ' ' || s_[i_] == '\t' || s_[i_] == '\r' || s_[i_] == '\n')) ++i_;
    }

    bool parseValue(JsonValue& out, std::string& err, int depth) {
        if (depth > kMaxDepth) { err = "JSON nesting too deep"; return false; }
        skipWs();
        if (i_ >= s_.size()) { err = "unexpected end of JSON"; return false; }
        const char c = s_[i_];
        if (c == '{') return parseObject(out, err, depth + 1);
        if (c == '[') return parseArray(out, err, depth + 1);
        if (c == '"') { out.type = JsonValue::String; return parseString(out.s, err); }
        if (c == 't' && s_.compare(i_, 4, "true") == 0) { i_ += 4; out.type = JsonValue::Bool; out.b = true; return true; }
        if (c == 'f' && s_.compare(i_, 5, "false") == 0) { i_ += 5; out.type = JsonValue::Bool; out.b = false; return true; }
        if (c == 'n' && s_.compare(i_, 4, "null") == 0) { i_ += 4; out.type = JsonValue::Null; return true; }
        if (c == '-' || (c >= '0' && c <= '9')) return parseNumber(out, err);
        err = "unexpected character in JSON";
        return false;
    }

    bool parseObject(JsonValue& out, std::string& err, int depth) {
        out = {};
        out.type = JsonValue::Object;
        ++i_;  // '{'
        skipWs();
        if (i_ < s_.size() && s_[i_] == '}') { ++i_; return true; }
        for (;;) {
            skipWs();
            if (i_ >= s_.size() || s_[i_] != '"') { err = "expected object key string"; return false; }
            std::string key;
            if (!parseString(key, err)) return false;
            skipWs();
            if (i_ >= s_.size() || s_[i_] != ':') { err = "expected ':' after object key"; return false; }
            ++i_;
            JsonValue val;
            if (!parseValue(val, err, depth)) return false;
            out.obj[std::move(key)] = std::move(val);
            skipWs();
            if (i_ >= s_.size()) { err = "unterminated JSON object"; return false; }
            if (s_[i_] == '}') { ++i_; return true; }
            if (s_[i_] != ',') { err = "expected ',' or '}' in JSON object"; return false; }
            ++i_;
        }
    }

    bool parseArray(JsonValue& out, std::string& err, int depth) {
        out = {};
        out.type = JsonValue::Array;
        ++i_;  // '['
        skipWs();
        if (i_ < s_.size() && s_[i_] == ']') { ++i_; return true; }
        for (;;) {
            JsonValue val;
            if (!parseValue(val, err, depth)) return false;
            out.arr.push_back(std::move(val));
            skipWs();
            if (i_ >= s_.size()) { err = "unterminated JSON array"; return false; }
            if (s_[i_] == ']') { ++i_; return true; }
            if (s_[i_] != ',') { err = "expected ',' or ']' in JSON array"; return false; }
            ++i_;
        }
    }

    static bool hex4(const std::string& s, size_t pos, uint32_t& out) {
        if (pos + 4 > s.size()) return false;
        out = 0;
        for (size_t k = 0; k < 4; ++k) {
            const char c = s[pos + k];
            uint32_t v = 0;
            if (c >= '0' && c <= '9') v = uint32_t(c - '0');
            else if (c >= 'a' && c <= 'f') v = uint32_t(c - 'a' + 10);
            else if (c >= 'A' && c <= 'F') v = uint32_t(c - 'A' + 10);
            else return false;
            out = (out << 4) | v;
        }
        return true;
    }

    static void appendUtf8(std::string& out, uint32_t cp) {
        if (cp <= 0x7F) {
            out.push_back(char(cp));
        } else if (cp <= 0x7FF) {
            out.push_back(char(0xC0 | (cp >> 6)));
            out.push_back(char(0x80 | (cp & 0x3F)));
        } else if (cp <= 0xFFFF) {
            out.push_back(char(0xE0 | (cp >> 12)));
            out.push_back(char(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(char(0x80 | (cp & 0x3F)));
        } else {
            out.push_back(char(0xF0 | (cp >> 18)));
            out.push_back(char(0x80 | ((cp >> 12) & 0x3F)));
            out.push_back(char(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(char(0x80 | (cp & 0x3F)));
        }
    }

    bool parseString(std::string& out, std::string& err) {
        out.clear();
        ++i_;  // '"'
        while (i_ < s_.size()) {
            const unsigned char c = static_cast<unsigned char>(s_[i_++]);
            if (c == '"') return true;
            if (c < 0x20) { err = "unescaped control character in JSON string"; return false; }
            if (c != '\\') { out.push_back(char(c)); continue; }
            if (i_ >= s_.size()) { err = "unterminated escape in JSON string"; return false; }
            const char e = s_[i_++];
            switch (e) {
            case '"': out.push_back('"'); break;
            case '\\': out.push_back('\\'); break;
            case '/': out.push_back('/'); break;
            case 'b': out.push_back('\b'); break;
            case 'f': out.push_back('\f'); break;
            case 'n': out.push_back('\n'); break;
            case 'r': out.push_back('\r'); break;
            case 't': out.push_back('\t'); break;
            case 'u': {
                uint32_t cp = 0;
                if (!hex4(s_, i_, cp)) { err = "invalid \\u escape in JSON string"; return false; }
                i_ += 4;
                if (cp >= 0xD800 && cp <= 0xDBFF) {
                    if (i_ + 6 > s_.size() || s_[i_] != '\\' || s_[i_ + 1] != 'u') {
                        err = "unpaired high surrogate in JSON string";
                        return false;
                    }
                    uint32_t lo = 0;
                    if (!hex4(s_, i_ + 2, lo) || lo < 0xDC00 || lo > 0xDFFF) {
                        err = "invalid low surrogate in JSON string";
                        return false;
                    }
                    i_ += 6;
                    cp = 0x10000 + (((cp - 0xD800) << 10) | (lo - 0xDC00));
                } else if (cp >= 0xDC00 && cp <= 0xDFFF) {
                    err = "unexpected low surrogate in JSON string";
                    return false;
                }
                appendUtf8(out, cp);
                break;
            }
            default:
                err = "invalid escape sequence in JSON string";
                return false;
            }
        }
        err = "unterminated JSON string";
        return false;
    }

    bool parseNumber(JsonValue& out, std::string& err) {
        const size_t start = i_;
        if (s_[i_] == '-') ++i_;
        if (i_ >= s_.size()) { err = "invalid JSON number"; return false; }
        if (s_[i_] == '0') {
            ++i_;
            if (i_ < s_.size() && s_[i_] >= '0' && s_[i_] <= '9') { err = "leading zero in JSON number"; return false; }
        } else if (s_[i_] >= '1' && s_[i_] <= '9') {
            while (i_ < s_.size() && s_[i_] >= '0' && s_[i_] <= '9') ++i_;
        } else {
            err = "invalid JSON number";
            return false;
        }
        bool hasFracOrExp = false;
        if (i_ < s_.size() && s_[i_] == '.') {
            hasFracOrExp = true;
            ++i_;
            if (i_ >= s_.size() || s_[i_] < '0' || s_[i_] > '9') { err = "invalid fractional JSON number"; return false; }
            while (i_ < s_.size() && s_[i_] >= '0' && s_[i_] <= '9') ++i_;
        }
        if (i_ < s_.size() && (s_[i_] == 'e' || s_[i_] == 'E')) {
            hasFracOrExp = true;
            ++i_;
            if (i_ < s_.size() && (s_[i_] == '+' || s_[i_] == '-')) ++i_;
            if (i_ >= s_.size() || s_[i_] < '0' || s_[i_] > '9') { err = "invalid exponent in JSON number"; return false; }
            while (i_ < s_.size() && s_[i_] >= '0' && s_[i_] <= '9') ++i_;
        }
        const std::string tok = s_.substr(start, i_ - start);
        std::istringstream in(tok);
        in.imbue(std::locale::classic());
        double val = 0.0;
        in >> val;
        if (in.fail() || !in.eof() || !std::isfinite(val)) {
            err = "JSON number out of range";
            return false;
        }
        out = {};
        out.type = JsonValue::Number;
        out.n = val;
        out.isInt = !hasFracOrExp;
        return true;
    }
};

constexpr const char* kAllowedFields[] = {
    "format",
    "version",
    "info",
    "output_gain_db",
    "polarity",
    "thru_element_db",
    "amp_floor_db",
    "release_end_db",
    "single_retrigger_seconds_per_60db",
    "attack_scale",
    "decay_scale",
    "release_scale",
    "filter_top_hz",
    "cutoff_offset_cents",
    "resonance_scale",
    "elfo_hz",
    "part_lfo_lag_seconds",
    "glide_tick_seconds",
};

constexpr const char* kAllowedInfoFields[] = {
    "id",
    "name",
    "description",
    "tags",
    "color",
    "revision",
    "parent",
    "hash",
    "origin",
};

bool isAllowedField(const std::string& key) {
    for (const char* f : kAllowedFields)
        if (key == f) return true;
    return false;
}

bool isAllowedInfoField(const std::string& key) {
    for (const char* f : kAllowedInfoFields)
        if (key == f) return true;
    return false;
}

bool readNumber(const std::map<std::string, JsonValue>& obj, const char* key, double lo, double hi, float& target, std::string& err) {
    auto it = obj.find(key);
    if (it == obj.end()) return true;
    if (it->second.type != JsonValue::Number || !std::isfinite(it->second.n)) {
        err = std::string("`") + key + "` is not a finite number";
        return false;
    }
    const double v = it->second.n;
    if (v < lo || v > hi) {
        std::ostringstream o;
        o.imbue(std::locale::classic());
        o << "`" << key << "` is " << v << ": " << lo << " to " << hi;
        err = o.str();
        return false;
    }
    target = float(v);
    return true;
}

bool hasControlChar(const std::string& s) {
    for (unsigned char c : s)
        if (c < 0x20 || c == 0x7f) return true;
    return false;
}

}  // namespace

bool isValidModelId(const std::string& id) {
    if (id.empty() || id.size() > 64) return false;
    for (unsigned char c : id) {
        const bool ok = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_';
        if (!ok) return false;
    }
    return true;
}

bool isSha256Hex(const std::string& s) {
    if (s.size() != 64) return false;
    for (unsigned char c : s) {
        const bool ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
        if (!ok) return false;
    }
    return true;
}

bool isBuiltInModelToken(const std::string& token) {
    return token.empty() || token == "0" || token == "neutral" || token == pcm::kNeutralModelId ||
           token == "oscairn" || token == pcm::kBuiltInModelId;
}

bool parseModelJson(const std::string& text, ModelEntry& out, std::string& error) {
    if (text.size() > kMaxModelFileBytes) {
        error = "larger than " + std::to_string(kMaxModelFileBytes) + " bytes";
        return false;
    }
    JsonValue root;
    JsonParser parser(text);
    if (!parser.parse(root, error)) {
        error = "not valid JSON: " + error;
        return false;
    }
    if (root.type != JsonValue::Object) {
        error = "not a JSON object";
        return false;
    }
    const auto& obj = root.obj;
    for (const auto& kv : obj) {
        if (!isAllowedField(kv.first)) {
            error = "unknown field `" + kv.first + "`";
            return false;
        }
    }

    auto fmtIt = obj.find("format");
    if (fmtIt == obj.end()) {
        error = std::string("no `format`: a sampler model says \"format\": \"") + pcm::kModelFormat + "\"";
        return false;
    }
    if (fmtIt->second.type != JsonValue::String || fmtIt->second.s != pcm::kModelFormat) {
        error = std::string("`format` is not \"") + pcm::kModelFormat + "\": not a sampler model";
        return false;
    }

    auto verIt = obj.find("version");
    if (verIt == obj.end()) {
        error = "no `version`";
        return false;
    }
    if (verIt->second.type != JsonValue::Number || !verIt->second.isInt || verIt->second.n != double(pcm::kModelVersion)) {
        error = "unsupported `version`: this sampler reads version " + std::to_string(pcm::kModelVersion);
        return false;
    }

    auto infoIt = obj.find("info");
    if (infoIt == obj.end() || infoIt->second.type != JsonValue::Object) {
        error = "missing or invalid `info` object";
        return false;
    }
    const auto& info = infoIt->second.obj;
    for (const auto& kv : info) {
        if (!isAllowedInfoField(kv.first)) {
            error = "unknown field `info." + kv.first + "`";
            return false;
        }
    }

    auto idIt = info.find("id");
    if (idIt == info.end()) { error = "no `info.id`"; return false; }
    if (idIt->second.type != JsonValue::String) { error = "`info.id` is not a string"; return false; }
    const std::string& id = idIt->second.s;
    if (id.empty() || id.size() > 64) { error = "`info.id` must be 1 to 64 bytes"; return false; }
    if (!isValidModelId(id)) {
        error = "`info.id` \"" + id + "\" has a character other than A-Z, a-z, 0-9, '.', '-' and '_'";
        return false;
    }

    auto nameIt = info.find("name");
    if (nameIt == info.end()) { error = "no `info.name`"; return false; }
    if (nameIt->second.type != JsonValue::String) { error = "`info.name` is not a string"; return false; }
    const std::string& name = nameIt->second.s;
    if (name.empty() || name.size() > 256) { error = "`info.name` must be 1 to 256 bytes"; return false; }
    if (hasControlChar(name)) { error = "`info.name` has a control character"; return false; }

    if (auto it = info.find("description"); it != info.end() && it->second.type != JsonValue::String) {
        error = "`info.description` is not a string";
        return false;
    }
    if (auto it = info.find("tags"); it != info.end()) {
        if (it->second.type != JsonValue::Array) { error = "`info.tags` is not an array"; return false; }
        for (const auto& tag : it->second.arr) {
            if (tag.type != JsonValue::String) { error = "`info.tags` entry is not a string"; return false; }
        }
    }
    for (const char* k : {"color", "revision", "parent", "hash"}) {
        if (auto it = info.find(k); it != info.end() && it->second.type != JsonValue::String) {
            error = std::string("`info.") + k + "` is not a string";
            return false;
        }
    }
    if (auto it = info.find("origin"); it != info.end() && it->second.type != JsonValue::Null && it->second.type != JsonValue::Object) {
        error = "`info.origin` must be null or an object";
        return false;
    }

    pcm::ModelConfig cfg = pcm::ModelConfig::neutral();
    if (!readNumber(obj, "output_gain_db", -24.0, 24.0, cfg.outputGainDb, error)) return false;
    if (auto it = obj.find("polarity"); it != obj.end()) {
        if (it->second.type != JsonValue::String || (it->second.s != "normal" && it->second.s != "inverted")) {
            error = "`polarity` must be \"normal\" or \"inverted\"";
            return false;
        }
        cfg.inverted = it->second.s == "inverted";
    }
    if (!readNumber(obj, "thru_element_db", -24.0, 0.0, cfg.thruElementDb, error)) return false;
    if (!readNumber(obj, "amp_floor_db", -120.0, -40.0, cfg.ampFloorDb, error)) return false;
    if (!readNumber(obj, "release_end_db", -120.0, -40.0, cfg.releaseEndDb, error)) return false;
    if (!readNumber(obj, "single_retrigger_seconds_per_60db", 0.001, 1.0, cfg.singleRetriggerSecondsPer60dB, error)) return false;
    if (!readNumber(obj, "attack_scale", 0.1, 10.0, cfg.attackScale, error)) return false;
    if (!readNumber(obj, "decay_scale", 0.1, 10.0, cfg.decayScale, error)) return false;
    if (!readNumber(obj, "release_scale", 0.1, 10.0, cfg.releaseScale, error)) return false;
    if (!readNumber(obj, "filter_top_hz", 1000.0, 9000.0, cfg.filterTopHz, error)) return false;
    if (!readNumber(obj, "cutoff_offset_cents", -2400.0, 2400.0, cfg.cutoffOffsetCents, error)) return false;
    if (!readNumber(obj, "resonance_scale", 0.25, 4.0, cfg.resonanceScale, error)) return false;
    if (!readNumber(obj, "elfo_hz", 0.1, 50.0, cfg.elfoHz, error)) return false;
    if (!readNumber(obj, "part_lfo_lag_seconds", 0.0, 0.5, cfg.partLfoLagSeconds, error)) return false;
    if (!readNumber(obj, "glide_tick_seconds", 0.001, 0.1, cfg.glideTickSeconds, error)) return false;

    out.id = id;
    out.name = name;
    out.sha256.clear();
    out.config = cfg;
    return true;
}

bool readModelFile(const std::string& path, ModelEntry& out, std::string& error) {
    std::ifstream f(path, std::ios::binary);
    if (!f) {
        error = path + ": cannot open file";
        return false;
    }
    std::string text;
    char buf[4096];
    while (f) {
        f.read(buf, sizeof buf);
        const std::streamsize n = f.gcount();
        if (n > 0) {
            if (text.size() + size_t(n) > kMaxModelFileBytes) {
                error = path + ": larger than " + std::to_string(kMaxModelFileBytes) + " bytes";
                return false;
            }
            text.append(buf, size_t(n));
        }
    }
    std::string why;
    if (!parseModelJson(text, out, why)) {
        error = path + ": " + why;
        return false;
    }
    out.path = path;
    return true;
}

std::vector<ModelEntry> discoverModels(const std::vector<std::string>& folders, std::vector<std::string>& refused) {
    namespace fs = std::filesystem;
    std::vector<ModelEntry> out;
    out.push_back(ModelEntry::oscairn());
    const std::string suffix = pcm::kModelFolderSuffix;
    for (const std::string& folder : folders) {
        std::error_code ec;
        if (!fs::is_directory(folder, ec)) continue;
        std::vector<fs::path> itemDocs;
        for (const auto& entry : fs::directory_iterator(folder, ec)) {
            if (ec) break;
            if (!entry.is_directory(ec)) continue;
            const std::string name = entry.path().filename().string();
            if (name.size() <= suffix.size() || name.compare(name.size() - suffix.size(), suffix.size(), suffix) != 0) continue;
            const fs::path doc = entry.path() / pcm::kModelDocName;
            if (fs::is_regular_file(doc, ec)) itemDocs.push_back(doc);
        }
        std::sort(itemDocs.begin(), itemDocs.end());
        for (const auto& file : itemDocs) {
            if (out.size() >= kMaxModels) {
                refused.push_back(file.string() + ": more than " + std::to_string(kMaxModels) + " models; this one and any after it are left out");
                std::sort(out.begin() + 1, out.end(), [](const ModelEntry& a, const ModelEntry& b) { return a.id < b.id; });
                return out;
            }
            ModelEntry m;
            std::string err;
            if (!readModelFile(file.string(), m, err)) {
                refused.push_back(err);
                continue;
            }
            const bool dup = isBuiltInModelToken(m.id) ||
                             std::any_of(out.begin(), out.end(), [&](const ModelEntry& e) { return e.id == m.id; });
            if (dup) {
                refused.push_back(file.string() + ": id " + m.id + " is already another model's; the first one is kept");
                continue;
            }
            out.push_back(std::move(m));
        }
    }
    std::sort(out.begin() + 1, out.end(), [](const ModelEntry& a, const ModelEntry& b) { return a.id < b.id; });
    return out;
}

}  // namespace pcmshell
