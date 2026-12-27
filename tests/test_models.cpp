// SPDX-License-Identifier: AGPL-3.0-or-later
// RFC 0052 library-item models (docs/models.md): built-in Oscairn default, oscairn.assets/draft-5
// item discovery, oscairn.item-choice/draft-1 set_item/get_item, mark_dirty, invalid item refusal,
// hidden read-only legacy Model parameter (id 65), state save/load with id+sha256 and safe fallback,
// per-note latching, and zero audio-thread allocations.
#include <clap/ext/log.h>
#include <clap/ext/state.h>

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
constexpr const char* kModelType = "org.oscairn.sampler.model";
constexpr const char* kPickerId = "model";
constexpr const char* kShaA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
constexpr const char* kShaB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

oscairn_item_t makeItem(const std::string& id, const std::string& name, const std::string& sha,
                        const std::string& path, uint32_t version = 1, const std::string& type = kModelType) {
    oscairn_item_t item{};
    std::snprintf(item.type, sizeof item.type, "%s", type.c_str());
    std::snprintf(item.id, sizeof item.id, "%s", id.c_str());
    std::snprintf(item.name, sizeof item.name, "%s", name.c_str());
    std::snprintf(item.sha256, sizeof item.sha256, "%s", sha.c_str());
    std::snprintf(item.path, sizeof item.path, "%s", path.c_str());
    item.version = version;
    return item;
}

struct ModelHost {
    std::vector<oscairn_item_t> items;
    std::vector<oscairn_item_t> snapshot;
    bool exposeAssets = true;
    int dirtyCount = 0;
    std::vector<std::string> logs;

    oscairn_host_assets_t assetsApi{};
    clap_host_log_t logApi{};
    clap_host_state_t stateApi{};
    clap_host_t host{};

    ModelHost() {
        const auto* base = testAssets();
        assetsApi.resolve = base->resolve;
        assetsApi.library_root = nullptr;
        assetsApi.create = nullptr;
        assetsApi.resolve_sample = base->resolve_sample;
        assetsApi.item_count = [](const clap_host_t* h, const char* type, uint32_t maxVersion) -> uint32_t {
            auto* self = static_cast<ModelHost*>(h->host_data);
            self->snapshot.clear();
            if (!type || std::strcmp(type, kModelType) != 0) return 0;
            for (const auto& it : self->items) {
                if (maxVersion == 0 || it.version <= maxVersion) self->snapshot.push_back(it);
            }
            return uint32_t(self->snapshot.size());
        };
        assetsApi.item_get = [](const clap_host_t* h, uint32_t index, oscairn_item_t* out) -> bool {
            auto* self = static_cast<ModelHost*>(h->host_data);
            if (!out || index >= self->snapshot.size()) return false;
            *out = self->snapshot[index];
            return true;
        };
        logApi.log = [](const clap_host_t* h, clap_log_severity, const char* msg) {
            auto* self = static_cast<ModelHost*>(h->host_data);
            if (msg) self->logs.emplace_back(msg);
        };
        stateApi.mark_dirty = [](const clap_host_t* h) {
            auto* self = static_cast<ModelHost*>(h->host_data);
            ++self->dirtyCount;
        };
        host = {CLAP_VERSION, this, "model-tests", "oscairn", "", "1",
                [](const clap_host_t* h, const char* id) -> const void* {
                    auto* self = static_cast<ModelHost*>(h->host_data);
                    if (!std::strcmp(id, CLAP_EXT_LOG)) return &self->logApi;
                    if (!std::strcmp(id, CLAP_EXT_STATE)) return &self->stateApi;
                    if (self->exposeAssets &&
                        (!std::strcmp(id, OSCAIRN_EXT_ASSETS) || !std::strcmp(id, OSCAIRN_EXT_ASSETS_DRAFT_4) ||
                         !std::strcmp(id, OSCAIRN_EXT_ASSETS_DRAFT_3) || !std::strcmp(id, OSCAIRN_EXT_ASSETS_DRAFT_2)))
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
    const oscairn_plugin_item_choice_t* itemChoice = nullptr;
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
        itemChoice = static_cast<const oscairn_plugin_item_choice_t*>(p->get_extension(p, OSCAIRN_EXT_ITEM_CHOICE));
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

    bool setItem(const oscairn_item_t* item, std::string* errOut = nullptr,
                 const char* picker = kPickerId, const char* type = kModelType) const {
        char msg[256] = {};
        const bool ok = itemChoice && itemChoice->set_item(p, picker, type, item, msg, sizeof msg);
        if (errOut) *errOut = msg;
        return ok;
    }
    bool getItem(std::string& idOut, std::string& shaOut, const char* picker = kPickerId) const {
        char id[65] = {}, sha[65] = {};
        if (!itemChoice || !itemChoice->get_item(p, picker, id, sha)) return false;
        idOut = id;
        shaOut = sha;
        return true;
    }

    long block(uint32_t frames, const std::vector<Bytes>& events = {}, bool countProcessAllocs = false) {
        InList in; in.ev = events;
        OutLog out; out.frames = frames; out.base = frame;
        std::vector<float> l(frames, 0.f), r(frames, 0.f);
        float* ch[2] = {l.data(), r.data()};
        clap_audio_buffer_t buf{}; buf.data32 = ch; buf.channel_count = 2;
        clap_process_t pr{};
        pr.steady_time = frame; pr.frames_count = frames; pr.in_events = &in.api; pr.out_events = &out.api;
        pr.audio_outputs = &buf; pr.audio_outputs_count = 1;
        if (streaming) streaming->settle(p);
        long allocs = 0;
        if (countProcessAllocs && allocGuardAvailable()) {
            allocGuardEnable(true);
            const long before = allocGuardCount();
            p->process(p, &pr);
            allocs = allocGuardCount() - before;
            allocGuardEnable(false);
        } else {
            p->process(p, &pr);
        }
        L.insert(L.end(), l.begin(), l.end());
        R.insert(R.end(), r.begin(), r.end());
        frame += frames;
        return allocs;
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

TEST(model_oscairn_default_and_hidden_readonly_param) {
    ModelHost mh;
    ModelInst inst(mh);
    CHECK(inst.itemChoice != nullptr);

    clap_param_info_t info{};
    CHECK(inst.params->get_info(inst.p, kModelId, &info));
    CHECK_EQ(info.id, kModelId);
    CHECK(std::string(info.name) == "Model");
    CHECK_EQ(info.min_value, 0.0);
    CHECK_EQ(info.max_value, 0.0);
    CHECK_EQ(info.default_value, 0.0);
    CHECK(info.flags & CLAP_PARAM_IS_HIDDEN);
    CHECK(info.flags & CLAP_PARAM_IS_STEPPED);
    CHECK(info.flags & CLAP_PARAM_IS_READONLY);
    CHECK(!(info.flags & CLAP_PARAM_IS_AUTOMATABLE));
    CHECK(!(info.flags & CLAP_PARAM_IS_MODULATABLE));

    CHECK_EQ(inst.value(kModelId), 0.0);
    CHECK(inst.text(kModelId, 0.0) == "Oscairn");
    double out = -1;
    CHECK(inst.fromText(kModelId, "Oscairn", out) && out == 0.0);
    CHECK(inst.fromText(kModelId, "Neutral", out) && out == 0.0);
    CHECK(inst.fromText(kModelId, "org.oscairn.sampler.neutral", out) && out == 0.0);
    CHECK(!inst.fromText(kModelId, "nonexistent", out));

    // Built-in Oscairn: get_item returns false; set_item(NULL) succeeds and marks dirty.
    std::string id, sha;
    CHECK(!inst.getItem(id, sha));
    const int dirtyBefore = mh.dirtyCount;
    CHECK(inst.setItem(nullptr));
    CHECK_EQ(mh.dirtyCount, dirtyBefore + 1);
    CHECK(!inst.getItem(id, sha));

    // Built-in state omits model= token so existing saved states stay compatible.
    const std::string saved = inst.save();
    CHECK(saved.find("model=") == std::string::npos);
}

TEST(model_item_choice_discovers_and_selects_yamaha_and_custom) {
    TempDir tmp("rfc52-items");
    const fs::path customDoc = tmp.path / "Alpha Quiet Inverted.osampler-model" / "model.json";
    writeTextFile(customDoc, R"({
      "format": "org.oscairn.sampler.model",
      "version": 1,
      "info": {
        "id": "com.example.sampler.alpha",
        "name": "Alpha Quiet Inverted",
        "description": "Custom model item for testing.",
        "tags": [],
        "color": "",
        "revision": "",
        "parent": "",
        "hash": "",
        "origin": null
      },
      "output_gain_db": -6.0205999,
      "polarity": "inverted"
    })");

    const std::string yamahaPath =
        std::string(PCM_SOURCE_DIR) + "/Models-Yamaha/Yamaha AWM2.osampler-model/model.json";
    const oscairn_item_t customItem = makeItem("com.example.sampler.alpha", "Alpha Quiet Inverted", kShaA, customDoc.string());
    const oscairn_item_t yamahaItem = makeItem("org.oscairn.sampler.yamaha-awm2", "Yamaha AWM2", kShaB, yamahaPath);

    ModelHost mh;
    mh.items = {customItem, yamahaItem};
    ModelInst inst(mh);

    CHECK(mh.logs.empty());
    clap_param_info_t info{};
    CHECK(inst.params->get_info(inst.p, kModelId, &info));
    CHECK_EQ(info.max_value, 2.0);
    CHECK(inst.text(kModelId, 0.0) == "Oscairn");
    CHECK(inst.text(kModelId, 1.0) == "Alpha Quiet Inverted");
    CHECK(inst.text(kModelId, 2.0) == "Yamaha AWM2");

    // Legacy param automation event on id 65 is ignored (read-only).
    inst.block(128, {param(0, kModelId, 2.0)});
    CHECK_EQ(inst.value(kModelId), 0.0);

    // Select Yamaha AWM2 via oscairn.item-choice/draft-1.
    const int dirtyBefore = mh.dirtyCount;
    CHECK(inst.setItem(&yamahaItem));
    CHECK_EQ(mh.dirtyCount, dirtyBefore + 1);
    std::string id, sha;
    CHECK(inst.getItem(id, sha));
    CHECK(id == "org.oscairn.sampler.yamaha-awm2");
    CHECK(sha == kShaB);
    CHECK_EQ(inst.value(kModelId), 2.0);

    // Renders cleanly under Yamaha AWM2.
    inst.block(128, {on(0, 1, 0, 60, 0.8)});
    inst.block(128);
    CHECK(peak(inst.L) > 0.01f);

    // Switching back to NULL selects Oscairn and marks dirty.
    CHECK(inst.setItem(nullptr));
    CHECK_EQ(mh.dirtyCount, dirtyBefore + 2);
    CHECK(!inst.getItem(id, sha));
    CHECK_EQ(inst.value(kModelId), 0.0);
}

TEST(model_item_choice_refuses_invalid_items_without_changing_state) {
    TempDir tmp("rfc52-invalid");
    const fs::path badUnknown = tmp.path / "Bad1.osampler-model" / "model.json";
    writeTextFile(badUnknown,
                  R"({"format":"org.oscairn.sampler.model","version":1,"info":{"id":"com.example.bad1","name":"Bad1"},"bogus":1})");
    const fs::path badFormat = tmp.path / "Bad2.osampler-model" / "model.json";
    writeTextFile(badFormat,
                  R"({"format":"org.oscairn.organ.voicing","version":1,"info":{"id":"com.example.bad2","name":"Bad2"}})");
    const fs::path badRange = tmp.path / "Bad3.osampler-model" / "model.json";
    writeTextFile(badRange,
                  R"({"format":"org.oscairn.sampler.model","version":1,"info":{"id":"com.example.bad3","name":"Bad3"},"output_gain_db":99})");
    const fs::path badJson = tmp.path / "Bad4.osampler-model" / "model.json";
    writeTextFile(badJson, "{not json");
    const fs::path goodDoc = tmp.path / "Good.osampler-model" / "model.json";
    writeTextFile(goodDoc,
                  R"({"format":"org.oscairn.sampler.model","version":1,"info":{"id":"com.example.good","name":"Good"}})");

    ModelHost mh;
    ModelInst inst(mh);
    const oscairn_item_t goodItem = makeItem("com.example.good", "Good", kShaA, goodDoc.string());
    CHECK(inst.setItem(&goodItem));
    const int dirtyBefore = mh.dirtyCount;

    std::string err;
    // Wrong picker and wrong type.
    CHECK(!inst.setItem(&goodItem, &err, "other", kModelType) && !err.empty());
    CHECK(!inst.setItem(&goodItem, &err, kPickerId, "org.oscairn.va.model") && !err.empty());
    // Unsupported version.
    const oscairn_item_t v2Item = makeItem("com.example.good", "Good", kShaA, goodDoc.string(), 2);
    CHECK(!inst.setItem(&v2Item, &err) && !err.empty());
    // Mismatched id.
    const oscairn_item_t mismatchItem = makeItem("com.example.other", "Good", kShaA, goodDoc.string());
    CHECK(!inst.setItem(&mismatchItem, &err) && !err.empty());
    // Invalid sha256.
    const oscairn_item_t badShaItem = makeItem("com.example.good", "Good", "not-a-sha", goodDoc.string());
    CHECK(!inst.setItem(&badShaItem, &err) && !err.empty());
    // Invalid documents.
    for (const auto& pair : std::vector<std::pair<const char*, fs::path>>{
             {"com.example.bad1", badUnknown},
             {"com.example.bad2", badFormat},
             {"com.example.bad3", badRange},
             {"com.example.bad4", badJson}}) {
        const oscairn_item_t bad = makeItem(pair.first, "Bad", kShaB, pair.second.string());
        err.clear();
        CHECK(!inst.setItem(&bad, &err) && !err.empty());
    }

    // Active model and dirty count are unchanged after all refusals.
    CHECK_EQ(mh.dirtyCount, dirtyBefore);
    std::string id, sha;
    CHECK(inst.getItem(id, sha));
    CHECK(id == "com.example.good");
    CHECK(sha == kShaA);
}

TEST(model_state_saves_id_and_sha256_and_falls_back_when_missing) {
    TempDir tmp("rfc52-state");
    const fs::path targetDoc = tmp.path / "Target.osampler-model" / "model.json";
    writeTextFile(targetDoc, R"({
      "format": "org.oscairn.sampler.model",
      "version": 1,
      "info": {"id": "com.example.sampler.target", "name": "Target"},
      "output_gain_db": -6.0
    })");
    const fs::path aaaDoc = tmp.path / "AAA.osampler-model" / "model.json";
    writeTextFile(aaaDoc, R"({
      "format": "org.oscairn.sampler.model",
      "version": 1,
      "info": {"id": "com.example.sampler.aaa", "name": "AAA"}
    })");

    const oscairn_item_t targetItem = makeItem("com.example.sampler.target", "Target", kShaA, targetDoc.string());
    const oscairn_item_t aaaItem = makeItem("com.example.sampler.aaa", "AAA", kShaB, aaaDoc.string());

    // Instance 1: Target at index 1.
    ModelHost mh1;
    mh1.items = {targetItem};
    ModelInst inst1(mh1);
    CHECK(inst1.setItem(&targetItem));
    const std::string saved = inst1.save();
    CHECK(saved.find("model=com.example.sampler.target") != std::string::npos);
    CHECK(saved.find(std::string("model_sha256=") + kShaA) != std::string::npos);

    // Instance 2: AAA sorts before Target, so Target moves to index 2.
    ModelHost mh2;
    mh2.items = {aaaItem, targetItem};
    ModelInst inst2(mh2);
    CHECK(inst2.load(saved));
    std::string id, sha;
    CHECK(inst2.getItem(id, sha));
    CHECK(id == "com.example.sampler.target");
    CHECK(sha == kShaA);
    CHECK_EQ(inst2.value(kModelId), 2.0);

    // Instance 3: Target NOT installed -> loads safely, logs warning, falls back to Oscairn.
    ModelHost mh3;
    ModelInst inst3(mh3);
    CHECK(inst3.load(saved));
    CHECK(!inst3.getItem(id, sha));
    CHECK_EQ(inst3.value(kModelId), 0.0);
    CHECK(!mh3.logs.empty());

    // Legacy state with model=org.oscairn.sampler.neutral loads cleanly as Oscairn.
    std::string legacy = saved;
    const size_t pos = legacy.find("model=com.example.sampler.target");
    CHECK(pos != std::string::npos);
    legacy.replace(pos, std::strlen("model=com.example.sampler.target"), "model=org.oscairn.sampler.neutral");
    CHECK(inst3.load(legacy));
    CHECK(!inst3.getItem(id, sha));
    CHECK_EQ(inst3.value(kModelId), 0.0);
}

TEST(model_latches_per_note_and_zero_audio_allocations) {
    TempDir tmp("rfc52-latch");
    const fs::path quietDoc = tmp.path / "Quiet Inverted.osampler-model" / "model.json";
    writeTextFile(quietDoc, R"({
      "format": "org.oscairn.sampler.model",
      "version": 1,
      "info": {"id": "com.example.sampler.quiet-inv", "name": "Quiet Inverted"},
      "output_gain_db": -6.0205999,
      "polarity": "inverted"
    })");
    const oscairn_item_t quietItem = makeItem("com.example.sampler.quiet-inv", "Quiet Inverted", kShaA, quietDoc.string());

    // Reference: Note 1 played entirely under Oscairn.
    ModelHost mhRef;
    mhRef.items = {quietItem};
    ModelInst ref(mhRef);
    ref.block(256, {on(0, 1, 0, 60, 0.8)});
    ref.block(256);

    // Test: Note 1 starts under Oscairn, then set_item switches to Quiet Inverted before block 2.
    ModelHost mhTest;
    mhTest.items = {quietItem};
    ModelInst inst(mhTest);
    inst.block(256, {on(0, 1, 0, 60, 0.8)});
    CHECK(inst.setItem(&quietItem));

    // Zero audio-thread allocations when picking up the new model during process().
    const long processAllocs = inst.block(256, {}, true);
    CHECK_EQ(processAllocs, 0L);

    // Sounding Note 1 must match Oscairn reference sample-for-sample!
    double maxDiff = 0.0;
    for (size_t i = 0; i < ref.L.size(); ++i)
        maxDiff = std::max(maxDiff, double(std::fabs(inst.L[i] - ref.L[i])));
    CHECK(maxDiff < 1e-6);

    // Note 2 started under Quiet Inverted is inverted and half amplitude (-6.0206 dB).
    ModelHost mhInv;
    mhInv.items = {quietItem};
    ModelInst inv(mhInv);
    CHECK(inv.setItem(&quietItem));
    inv.block(256, {on(0, 2, 0, 60, 0.8)});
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

TEST(model_layout_and_type_declaration) {
    std::ifstream lf(PCM_SOURCE_DIR "/Layouts/sampler.json");
    std::string layout((std::istreambuf_iterator<char>(lf)), {});
    CHECK(!layout.empty());
    CHECK(layout.find("\"id\": 65") == std::string::npos);
    CHECK(layout.find("\"element\": \"item-picker\"") != std::string::npos);
    CHECK(layout.find("\"id\": \"model\"") != std::string::npos);
    CHECK(layout.find("\"type\": \"org.oscairn.sampler.model\"") != std::string::npos);
    CHECK(layout.find("\"none\": \"Oscairn\"") != std::string::npos);

    std::ifstream tf(PCM_SOURCE_DIR "/Types/org.oscairn.sampler/model.json");
    std::string typeDoc((std::istreambuf_iterator<char>(tf)), {});
    CHECK(!typeDoc.empty());
    CHECK(typeDoc.find("\"org.oscairn.sampler.model\"") != std::string::npos);
    CHECK(typeDoc.find("\".osampler-model\"") != std::string::npos);
}

TEST(roland_zencore_model_loads_and_sets_widget_model_kind) {
    const std::string modelPath =
        PCM_SOURCE_DIR "/Models-Roland/Roland ZEN-Core.osampler-model/model.json";
    ModelHost mh;
    const auto zenItem = makeItem("org.oscairn.sampler.roland-zencore", "Roland ZEN-Core", kShaA, modelPath);
    mh.items = {zenItem};
    ModelInst inst(mh, false);
    CHECK(inst.setItem(&zenItem));

    // Load a 4-partial ZEN-Core hybrid sound (VA Saw + SuperSAW + Ring + PKG/LPF2/LPF3 + elfo2 + estep).
    const std::string zenSnd =
        "oscairn-sampler-sound/0\n"
        "part pair01_structure=2 pair01_depth=96 pair23_structure=4 pair23_depth=64\n"
        "sample " + sampleRef("mono") + "\n"
        "element osc_type=1 fil_type=22 fil_cutoff=512 fil_resonance=64 elfo2_pitch_depth=16 ampeg_attack=0\n"
        "element osc_type=5 osc_detune=48 osc_mix=96 fil_type=23 fil_cutoff=700 ampeg_attack=0\n"
        "element osc_type=2 osc_pw=40 fil_type=24 fil_cutoff=600 fil_resonance=80 estep_mode=1 estep_amp_depth=24 estep_step1=-40 estep_step2=40 ampeg_attack=0\n"
        "element osc_type=6 fil_type=23 fil_cutoff=500 ampeg_attack=0\n"
        "region key=0-127 root=60 element=0 sample=0\n"
        "region key=0-127 root=60 element=1 sample=0\n"
        "region key=0-127 root=60 element=2 sample=0\n"
        "region key=0-127 root=60 element=3 sample=0\n";
    Stream s;
    s.data = stateWith(zenSnd);
    CHECK(inst.state->load(inst.p, &s.in));
    CHECK(inst.setItem(&zenItem));

    // Verify elements widget-data feed reports model_kind == 1.0 (ZEN-Core Partials 1-4).
    struct FeedInfo {
        clap_id id;
        char name[64];
        uint32_t max_length;
        uint32_t follows;
    };
    struct WidgetData {
        uint32_t (CLAP_ABI* feed_count)(const clap_plugin_t*);
        bool (CLAP_ABI* feed)(const clap_plugin_t*, uint32_t, FeedInfo*);
        uint32_t (CLAP_ABI* feed_read)(const clap_plugin_t*, clap_id, float*, uint32_t);
    };
    const auto* wd = static_cast<const WidgetData*>(
        inst.p->get_extension(inst.p, "oscairn.widget-data/draft-1"));
    CHECK(wd != nullptr);
    if (wd) {
        FeedInfo info{};
        CHECK(wd->feed(inst.p, 0, &info));
        std::vector<float> buf(info.max_length, 0.0f);
        const uint32_t got = wd->feed_read(inst.p, info.id, buf.data(), uint32_t(buf.size()));
        CHECK(got >= 4u);
        CHECK_EQ(buf[0], 4.0f);  // 4 active partials
        CHECK_EQ(buf[2], 1.0f);  // model_kind == 1.0 (ZEN-Core Partials)
        CHECK_EQ(buf[3], 1.0f);  // has_sound
    }

    // Play a note and confirm finite, audible output with zero audio-thread allocations.
    const long allocs = inst.block(512, {on(0, 1, 0, 60, 0.9)}, true);
    CHECK_EQ(allocs, 0L);
    float peak = 0.0f;
    bool allFinite = true;
    for (float x : inst.L) {
        allFinite &= std::isfinite(x);
        peak = std::max(peak, std::fabs(x));
    }
    CHECK(allFinite);
    CHECK(peak > 0.02f);
}
