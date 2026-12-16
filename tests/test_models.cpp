// SPDX-License-Identifier: AGPL-3.0-or-later
// Asset-based models (docs/models.md): Neutral built-in default, shipped Models/yamaha-awm2.json,
// custom user models via oscairn.assets library_root, strict JSON validation, state save/load by
// stable model ID (omitted when Neutral, safe fallback when missing), and per-note latching.
#include <clap/ext/log.h>

#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "host.h"

namespace {

namespace fs = std::filesystem;

constexpr clap_id kModelId = 65;

struct ModelHost {
    std::string shippedRoot;  // library_root for org.oscairn.sampler.models
    std::string userRoot;     // library_root for org.oscairn.sampler.user-models
    bool exposeAssets = true;
    std::vector<std::string> logs;

    oscairn_host_assets_t assetsApi{};
    clap_host_log_t logApi{};
    clap_host_t host{};

    ModelHost() {
        const auto* base = testAssets();
        assetsApi.resolve = base->resolve;
        assetsApi.create = nullptr;
        assetsApi.resolve_sample = base->resolve_sample;
        assetsApi.library_root = [](const void* owner, const char* libId, const char*, char* out, uint32_t cap) -> bool {
            const auto* h = static_cast<const clap_host_t*>(owner);
            const auto* self = static_cast<const ModelHost*>(h->host_data);
            if (!libId || !out || !cap) return false;
            std::string root;
            if (!std::strcmp(libId, "org.oscairn.sampler.models")) root = self->shippedRoot;
            else if (!std::strcmp(libId, "org.oscairn.sampler.user-models")) root = self->userRoot;
            if (root.empty() || root.size() + 1 > cap) return false;
            std::snprintf(out, cap, "%s", root.c_str());
            return true;
        };
        logApi.log = [](const clap_host_t* h, clap_log_severity, const char* msg) {
            auto* self = static_cast<ModelHost*>(h->host_data);
            if (msg) self->logs.emplace_back(msg);
        };
        host = {CLAP_VERSION, this, "model-tests", "oscairn", "", "1",
                [](const clap_host_t* h, const char* id) -> const void* {
                    auto* self = static_cast<ModelHost*>(h->host_data);
                    if (!std::strcmp(id, CLAP_EXT_LOG)) return &self->logApi;
                    if (self->exposeAssets && (!std::strcmp(id, OSCAIRN_EXT_ASSETS) || !std::strcmp(id, OSCAIRN_EXT_ASSETS_DRAFT_3) ||
                                               !std::strcmp(id, OSCAIRN_EXT_ASSETS_DRAFT_2)))
                        return &self->assetsApi;
                    return nullptr;
                },
                [](const clap_host_t*) {}, [](const clap_host_t*) {}, [](const clap_host_t*) {}};
    }
};

struct ModelInst {
    const clap_plugin_t* p = nullptr;
    const clap_plugin_params_t* params = nullptr;
    const clap_plugin_state_t* state = nullptr;
    const StreamingExt* streaming = nullptr;
    std::vector<float> L, R;
    long frame = 0;

    explicit ModelInst(ModelHost& mh, bool loadDefaultSound = true) {
        auto& lib = library();
        if (!lib.factory) { ++g_failures; return; }
        p = lib.factory->create_plugin(lib.factory, &mh.host, kId);
        if (!p) { ++g_failures; return; }
        p->init(p);
        p->on_main_thread(p);
        params = static_cast<const clap_plugin_params_t*>(p->get_extension(p, CLAP_EXT_PARAMS));
        state = static_cast<const clap_plugin_state_t*>(p->get_extension(p, CLAP_EXT_STATE));
        streaming = static_cast<const StreamingExt*>(p->get_extension(p, "org.oscairn.sampler.streaming/draft-1"));
        p->activate(p, kRate, 1, 4096);
        p->start_processing(p);
        if (loadDefaultSound && mh.exposeAssets && state) {
            Stream s; s.data = stateWith(kSound);
            CHECK(state->load(p, &s.in));
        }
    }
    ~ModelInst() {
        if (p) { p->stop_processing(p); p->deactivate(p); p->destroy(p); }
    }
    ModelInst(const ModelInst&) = delete;

    double value(clap_id id) const { double v = -1; params->get_value(p, id, &v); return v; }
    std::string text(clap_id id, double v) const {
        char buf[128] = {};
        return params->value_to_text(p, id, v, buf, sizeof buf) ? std::string(buf) : std::string();
    }
    bool fromText(clap_id id, const char* s, double& out) const { return params->text_to_value(p, id, s, &out); }
    std::string save() const { Stream s; return state->save(p, &s.out) ? s.data : std::string(); }
    bool load(const std::string& d) const { Stream s; s.data = d; return state->load(p, &s.in); }

    void block(uint32_t frames, const std::vector<Bytes>& events = {}) {
        InList in; in.ev = events;
        OutLog out; out.frames = frames; out.base = frame;
        std::vector<float> l(frames, 0.f), r(frames, 0.f);
        float* ch[2] = {l.data(), r.data()};
        clap_audio_buffer_t buf{}; buf.data32 = ch; buf.channel_count = 2;
        clap_process_t pr{};
        pr.steady_time = frame; pr.frames_count = frames; pr.in_events = &in.api; pr.out_events = &out.api;
        pr.audio_outputs = &buf; pr.audio_outputs_count = 1;
        if (streaming) streaming->settle(p);
        p->process(p, &pr);
        L.insert(L.end(), l.begin(), l.end());
        R.insert(R.end(), r.begin(), r.end());
        frame += frames;
    }
};

struct TempDir {
    fs::path path;
    explicit TempDir(const char* prefix) {
        path = fs::path(g_assetDir) / prefix;
        fs::remove_all(path);
        fs::create_directories(path);
    }
    ~TempDir() {
        std::error_code ec;
        fs::remove_all(path, ec);
    }
};

void writeTextFile(const fs::path& p, const std::string& content) {
    fs::create_directories(p.parent_path());
    std::ofstream f(p, std::ios::binary);
    f.write(content.data(), std::streamsize(content.size()));
}

}  // namespace

TEST(model_neutral_default_with_zero_files) {
    ModelHost mh;  // no shippedRoot, no userRoot
    ModelInst inst(mh);
    clap_param_info_t info{};
    CHECK(inst.params->get_info(inst.p, kModelId, &info));
    CHECK_EQ(info.id, kModelId);
    CHECK(std::string(info.name) == "Model");
    CHECK_EQ(info.min_value, 0.0);
    CHECK_EQ(info.max_value, 0.0);
    CHECK_EQ(info.default_value, 0.0);
    CHECK(info.flags & CLAP_PARAM_IS_STEPPED);
    CHECK(info.flags & CLAP_PARAM_IS_AUTOMATABLE);
    CHECK(!(info.flags & CLAP_PARAM_IS_MODULATABLE));
    CHECK_EQ(inst.value(kModelId), 0.0);
    CHECK(inst.text(kModelId, 0.0) == "Neutral");
    double out = -1;
    CHECK(inst.fromText(kModelId, "Neutral", out) && out == 0.0);
    CHECK(inst.fromText(kModelId, "neutral", out) && out == 0.0);
    CHECK(inst.fromText(kModelId, "org.oscairn.sampler.neutral", out) && out == 0.0);
    CHECK(!inst.fromText(kModelId, "nonexistent", out));
    // Neutral state omits model= token so existing saved states stay byte-compatible.
    const std::string saved = inst.save();
    CHECK(saved.find("model=") == std::string::npos);
}

TEST(model_loads_shipped_yamaha_awm2_and_user_models_sorted_by_id) {
    TempDir userLib("user-models-lib");
    writeTextFile(userLib.path / "Models" / "zzz-custom.json", R"({
      "kind": "org.oscairn.sampler/model",
      "version": 1,
      "id": "com.example.sampler.alpha",
      "name": "Alpha Quiet Inverted",
      "notes": "Custom user model for testing.",
      "output_gain_db": -6.0205999,
      "polarity": "inverted"
    })");

    ModelHost mh;
    mh.shippedRoot = PCM_SOURCE_DIR;  // contains Models/yamaha-awm2.json
    mh.userRoot = userLib.path.string();
    ModelInst inst(mh);

    CHECK(mh.logs.empty());
    clap_param_info_t info{};
    CHECK(inst.params->get_info(inst.p, kModelId, &info));
    // Index 0 = Neutral, then sorted by id: com.example.sampler.alpha (1), org.oscairn.sampler.yamaha-awm2 (2).
    CHECK_EQ(info.max_value, 2.0);
    CHECK(inst.text(kModelId, 0.0) == "Neutral");
    CHECK(inst.text(kModelId, 1.0) == "Alpha Quiet Inverted");
    CHECK(inst.text(kModelId, 2.0) == "Yamaha AWM2");

    double out = -1;
    CHECK(inst.fromText(kModelId, "Yamaha AWM2", out) && out == 2.0);
    CHECK(inst.fromText(kModelId, "org.oscairn.sampler.yamaha-awm2", out) && out == 2.0);
    CHECK(inst.fromText(kModelId, "com.example.sampler.alpha", out) && out == 1.0);
    CHECK(inst.fromText(kModelId, "1", out) && out == 1.0);

    // Selecting Yamaha AWM2 renders cleanly.
    inst.block(128, {param(0, kModelId, 2.0), on(0, 1, 0, 60, 0.8)});
    inst.block(128);
    CHECK_EQ(inst.value(kModelId), 2.0);
    CHECK(peak(inst.L) > 0.01f);
}

TEST(model_rejects_invalid_and_unknown_fields) {
    TempDir badLib("bad-models-lib");
    writeTextFile(badLib.path / "Models" / "01-unknown-field.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"com.example.bad1","name":"Bad1","bogus":1})");
    writeTextFile(badLib.path / "Models" / "02-wrong-kind.json",
                  R"({"kind":"org.oscairn.organ/voicing","version":1,"id":"com.example.bad2","name":"Bad2"})");
    writeTextFile(badLib.path / "Models" / "03-wrong-version.json",
                  R"({"kind":"org.oscairn.sampler/model","version":2,"id":"com.example.bad3","name":"Bad3"})");
    writeTextFile(badLib.path / "Models" / "04-out-of-range.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"com.example.bad4","name":"Bad4","output_gain_db":99})");
    writeTextFile(badLib.path / "Models" / "05-bad-polarity.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"com.example.bad5","name":"Bad5","polarity":"sideways"})");
    writeTextFile(badLib.path / "Models" / "06-bad-id.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"bad/id","name":"Bad6"})");
    writeTextFile(badLib.path / "Models" / "07-dup-neutral.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"org.oscairn.sampler.neutral","name":"Fake Neutral"})");
    writeTextFile(badLib.path / "Models" / "08-malformed.json", "{not json");
    writeTextFile(badLib.path / "Models" / "09-good.json",
                  R"({"kind":"org.oscairn.sampler/model","version":1,"id":"com.example.good","name":"Good"})");

    ModelHost mh;
    mh.userRoot = badLib.path.string();
    ModelInst inst(mh);

    clap_param_info_t info{};
    CHECK(inst.params->get_info(inst.p, kModelId, &info));
    CHECK_EQ(info.max_value, 1.0);  // Neutral + Good only
    CHECK(inst.text(kModelId, 1.0) == "Good");
    CHECK_EQ(mh.logs.size(), 8u);   // all 8 invalid/duplicate files logged
}

TEST(model_state_saves_by_id_and_falls_back_when_missing) {
    TempDir libA("state-lib-a");
    writeTextFile(libA.path / "Models" / "b.json", R"({
      "kind": "org.oscairn.sampler/model",
      "version": 1,
      "id": "com.example.sampler.target",
      "name": "Target",
      "output_gain_db": -6.0
    })");

    // Instance 1: Target is at index 1.
    ModelHost mh1;
    mh1.userRoot = libA.path.string();
    ModelInst inst1(mh1);
    inst1.block(128, {param(0, kModelId, 1.0)});
    CHECK_EQ(inst1.value(kModelId), 1.0);
    const std::string saved = inst1.save();
    CHECK(saved.find("model=com.example.sampler.target") != std::string::npos);

    // Instance 2: add another model that sorts BEFORE Target, so Target moves to index 2!
    TempDir libB("state-lib-b");
    writeTextFile(libB.path / "Models" / "a.json", R"({
      "kind": "org.oscairn.sampler/model",
      "version": 1,
      "id": "com.example.sampler.aaa",
      "name": "AAA"
    })");
    writeTextFile(libB.path / "Models" / "b.json", R"({
      "kind": "org.oscairn.sampler/model",
      "version": 1,
      "id": "com.example.sampler.target",
      "name": "Target",
      "output_gain_db": -6.0
    })");
    ModelHost mh2;
    mh2.userRoot = libB.path.string();
    ModelInst inst2(mh2);
    CHECK(inst2.text(kModelId, 2.0) == "Target");
    CHECK(inst2.load(saved));
    CHECK_EQ(inst2.value(kModelId), 2.0);  // restored by stable ID, not index 1!

    // Instance 3: Target is NOT installed -> loads safely and falls back to Neutral (0) with a log warning.
    ModelHost mh3;
    ModelInst inst3(mh3);
    CHECK(inst3.load(saved));
    CHECK_EQ(inst3.value(kModelId), 0.0);
    CHECK(!mh3.logs.empty());
}

TEST(model_latches_per_note_without_affecting_sounding_notes) {
    TempDir userLib("latch-lib");
    writeTextFile(userLib.path / "Models" / "quiet-inv.json", R"({
      "kind": "org.oscairn.sampler/model",
      "version": 1,
      "id": "com.example.sampler.quiet-inv",
      "name": "Quiet Inverted",
      "output_gain_db": -6.0205999,
      "polarity": "inverted"
    })");

    // Reference: Note 1 played entirely under Neutral.
    ModelHost mhRef;
    mhRef.userRoot = userLib.path.string();
    ModelInst ref(mhRef);
    ref.block(256, {on(0, 1, 0, 60, 0.8)});
    ref.block(256);

    // Test: Note 1 starts under Neutral, then Model switches to Quiet Inverted at block 2.
    ModelHost mhTest;
    mhTest.userRoot = userLib.path.string();
    ModelInst inst(mhTest);
    inst.block(256, {on(0, 1, 0, 60, 0.8)});
    inst.block(256, {param(0, kModelId, 1.0)});
    CHECK_EQ(inst.value(kModelId), 1.0);

    // Sounding Note 1 must match Neutral reference sample-for-sample!
    double maxDiff = 0.0;
    for (size_t i = 0; i < ref.L.size(); ++i)
        maxDiff = std::max(maxDiff, double(std::fabs(inst.L[i] - ref.L[i])));
    CHECK(maxDiff < 1e-6);

    // Now start Note 2 under Quiet Inverted (on a fresh instance or after killing Note 1):
    // it must be inverted and half amplitude (-6.0206 dB).
    ModelHost mhInv;
    mhInv.userRoot = userLib.path.string();
    ModelInst inv(mhInv);
    inv.block(256, {param(0, kModelId, 1.0), on(0, 2, 0, 60, 0.8)});
    inv.block(256);

    double maxInvDiff = 0.0;
    float refPeak = 0.0f;
    for (size_t i = 0; i < ref.L.size(); ++i) {
        refPeak = std::max(refPeak, std::fabs(ref.L[i]));
        maxInvDiff = std::max(maxInvDiff, double(std::fabs(inv.L[i] - (-0.5f * ref.L[i]))));
    }
    CHECK(refPeak > 0.01f);
    CHECK(maxInvDiff < 1e-4);
}

TEST(model_not_on_layout_player_pages) {
    std::ifstream f(PCM_SOURCE_DIR "/Layouts/sampler.json");
    std::string content((std::istreambuf_iterator<char>(f)), {});
    CHECK(!content.empty());
    CHECK(content.find("\"id\": 65") == std::string::npos);
}
