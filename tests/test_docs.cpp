// SPDX-License-Identifier: AGPL-3.0-or-later
// docs/parameters.md and the code agree (oscairn/sampler#60).
//
// Checked against the code: every parameter the plugin reports through the CLAP ABI (id, name,
// min, max, default, stepped, read-only, modulatable) against docs/parameters.md's table, and
// every patch-text key against params.rs's PARAMS; every OSCAIRN_SAMPLER_* string literal
// read from the crates' src/*.rs against the "## Hidden settings" table (both directions).
// Layouts/sampler.json: its format, version and the parameter ids its pages name.
// Not checked: the "what it does" column, a default written as text (the knobs' "the sound's own
// value"), and the hidden settings' values, default and what-it-does columns (free text).
// The two tests report drift through fail() (a CHECK prints only its file:line, which cannot name
// the parameter or field that drifted), so a failed check names the id, the field and both values.
#include <dirent.h>
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <regex>
#include <set>
#include <sstream>
#include <string>
#include <vector>

#include "check.h"
#include "host.h"

namespace {

std::string readAll(const std::string& path) {
    std::ifstream f(path, std::ios::binary);
    if (!f) return {};
    std::ostringstream o;
    o << f.rdbuf();
    return o.str();
}

std::string trim(std::string s) {
    size_t a = s.find_first_not_of(" \t\r\n");
    size_t b = s.find_last_not_of(" \t\r\n");
    return a == std::string::npos ? std::string() : s.substr(a, b - a + 1);
}

std::vector<std::string> split(const std::string& s, const std::string& sep) {
    std::vector<std::string> out;
    size_t p = 0;
    while (true) {
        size_t q = s.find(sep, p);
        out.push_back(s.substr(p, q == std::string::npos ? std::string::npos : q - p));
        if (q == std::string::npos) return out;
        p = q + sep.size();
    }
}

// A number as the doc writes it: decimal, or a power with an optional subtraction ("2^32-1").
bool number(const std::string& in, double& out) {
    std::string t = trim(in);
    if (t.empty()) return false;
    size_t p = t.find('^');
    if (p != std::string::npos) {
        char* e1 = nullptr;
        const double b = std::strtod(t.c_str(), &e1);
        if (e1 != t.c_str() + p) return false;
        char* e2 = nullptr;
        const long ex = std::strtol(t.c_str() + p + 1, &e2, 10);
        if (e2 == t.c_str() + p + 1) return false;
        double v = std::pow(b, double(ex));
        if (*e2 == '-') {
            char* e3 = nullptr;
            const double sub = std::strtod(e2 + 1, &e3);
            if (!e3 || *e3 != 0) return false;
            v -= sub;
        } else if (*e2 != 0) return false;
        out = v;
        return true;
    }
    char* e = nullptr;
    out = std::strtod(t.c_str(), &e);
    return e != t.c_str() && *e == 0;
}

// One id, or a range "a-b".
bool oneId(const std::string& s, std::vector<uint32_t>& ids) {
    const size_t dash = s.find('-');
    if (dash == std::string::npos) {
        char* e = nullptr;
        const long v = std::strtol(s.c_str(), &e, 10);
        if (e == s.c_str() || *e != 0 || v < 0) return false;
        ids.push_back(uint32_t(v));
        return true;
    }
    char* e1 = nullptr;
    const long a = std::strtol(s.c_str(), &e1, 10);
    if (e1 != s.c_str() + dash) return false;
    char* e2 = nullptr;
    const long b = std::strtol(s.c_str() + dash + 1, &e2, 10);
    if (e2 == s.c_str() + dash + 1 || *e2 != 0 || a < 0 || b < a) return false;
    for (long v = a; v <= b; ++v) ids.push_back(uint32_t(v));
    return true;
}

bool parseIds(const std::string& s, std::vector<uint32_t>& ids) {
    if (s.find(',') != std::string::npos) {
        for (const auto& part : split(s, std::string(","))) if (!oneId(trim(part), ids)) return false;
        return !ids.empty();
    }
    return oneId(trim(s), ids);
}

struct Row {
    std::vector<uint32_t> ids;
    std::vector<std::string> cells;  // id | name | patch-text key | range | default | what it does
};

// The table rows of path whose first cell is an id, a comma list of ids or an id range.
std::vector<Row> rows(const std::string& path) {
    std::vector<Row> out;
    std::ifstream f(path);
    if (!f) return out;
    std::string line;
    while (std::getline(f, line)) {
        if (line.empty() || line[0] != '|') continue;
        std::vector<std::string> cells;
        for (const auto& c : split(line, std::string("|"))) {
            std::string cell = trim(c);
            cell.erase(std::remove(cell.begin(), cell.end(), '`'), cell.end());
            cells.push_back(cell);
        }
        // cells[0] is empty (the line starts with '|'); the id is cells[1].
        if (cells.size() < 6) continue;
        Row r;
        if (!parseIds(cells[1], r.ids)) continue;
        r.cells = {cells[1], cells[2], cells[3], cells[4], cells[5]};
        out.push_back(r);
    }
    return out;
}

// The name the doc's row gives id: a list cell names each id, a range cell's "1-8" is the id's
// position in the range.
std::string rowName(const Row& r, uint32_t id) {
    if (r.ids.size() == 1) return r.cells[1];
    if (r.cells[1].find(',') != std::string::npos) {
        const auto names = split(r.cells[1], std::string(","));
        for (size_t k = 0; k < r.ids.size() && k < names.size(); ++k) if (r.ids[k] == id) return trim(names[k]);
        return {};
    }
    const std::regex re(R"(([0-9]+)-([0-9]+))");
    return std::regex_replace(r.cells[1], re, std::to_string(id - r.ids.front() + 1));
}

// The patch-text key the doc's row gives id, with the same substitution.
std::string rowKey(const Row& r, uint32_t id) {
    if (r.ids.size() == 1) return r.cells[2];
    if (r.cells[2].find(',') != std::string::npos) {
        const auto keys = split(r.cells[2], std::string(","));
        for (size_t k = 0; k < r.ids.size() && k < keys.size(); ++k) if (r.ids[k] == id) return trim(keys[k]);
        return {};
    }
    const size_t p = r.cells[2].find("..");
    if (p == std::string::npos) return {};
    const std::string left = r.cells[2].substr(0, p);
    const size_t a = left.find_first_of("0123456789");
    if (a == std::string::npos) return {};
    const size_t b = left.find_last_of("0123456789");
    return left.substr(0, a) + std::to_string(id - r.ids.front() + 1) + left.substr(b + 1);
}

struct Range {
    double min = 0, max = 0;
    bool dynamicMax = false;
    bool stepped = false, readOnly = false;
};

bool parseRange(const std::string& cell, Range& r) {
    std::string t = cell;
    r.stepped = t.find(", stepped") != std::string::npos;
    r.readOnly = t.find("read-only") != std::string::npos;
    for (const char* m : {", stepped", ", read-only", "read-only"}) {
        const size_t p = t.find(m);
        if (p != std::string::npos) t.erase(p, std::strlen(m));
    }
    t = trim(t);
    std::string a, b;
    const size_t p = t.find("..");
    if (p != std::string::npos) {
        a = t.substr(0, p);
        b = t.substr(p + 2);
    } else {
        const size_t q = t.find(" or ");
        if (q == std::string::npos) return false;
        a = t.substr(0, q);
        b = t.substr(q + 4);
    }
    if (trim(b) == "N-1") {
        r.dynamicMax = true;
        return number(a, r.min);
    }
    return number(a, r.min) && number(b, r.max);
}

// The keys of params.rs's PARAMS, in index order: a row's second string, or the key its macro gives (the macros' bodies
// are not parsed).
std::vector<std::string> paramKeys(const std::string& source) {
    std::vector<std::string> keys;
    const size_t begin = source.find("pub static PARAMS: ");
    if (begin == std::string::npos) return keys;
    const size_t end = source.find("\n]);", begin);
    if (end == std::string::npos) return keys;
    const std::string body = source.substr(begin, end - begin);
    const std::regex re(R"re(\w+\("[^"]*", "([^"]*)",|(knob|element(?:_[a-z_]+)?)!\(([0-9]+)\))re");
    for (std::sregex_iterator it(body.begin(), body.end(), re), last; it != last; ++it) {
        const auto& m = *it;
        if (m[1].matched) {
            keys.push_back(m[1].str());
        } else {
            const std::string macro = m[2].str();
            const std::string num = m[3].str();
            if (macro == "knob") keys.push_back("knob" + num);
            else if (macro == "element") keys.push_back("element" + num + "_level");
            else keys.push_back("element" + num + macro.substr(7));
        }
    }
    return keys;
}

// Every OSCAIRN_SAMPLER_* string literal in dir's *.rs.
std::set<std::string> envNames(const std::string& dir) {
    std::set<std::string> out;
    DIR* d = opendir(dir.c_str());
    if (!d) return out;
    const std::regex re(R"("OSCAIRN_SAMPLER_[A-Z0-9_]+")");
    while (dirent* e = readdir(d)) {
        const std::string name = e->d_name;
        if (name.size() < 3 || name.compare(name.size() - 3, 3, ".rs")) continue;
        const std::string text = readAll(dir + "/" + name);
        for (std::sregex_iterator it(text.begin(), text.end(), re), last; it != last; ++it)
            out.insert(it->str().substr(1, it->str().size() - 2));
    }
    closedir(d);
    return out;
}

// The names in docs/parameters.md's "## Hidden settings" table.
std::set<std::string> hiddenNames(const std::string& path) {
    std::set<std::string> out;
    std::ifstream f(path);
    if (!f) return out;
    std::string line;
    bool in = false;
    while (std::getline(f, line)) {
        if (line.rfind("## ", 0) == 0) in = line.rfind("## Hidden settings", 0) == 0;
        if (!in || line.empty() || line[0] != '|') continue;
        if (line.find("---") != std::string::npos) continue;
        const auto cells = split(line, std::string("|"));
        if (cells.size() < 3) continue;
        std::string name = trim(cells[1]);
        name.erase(std::remove(name.begin(), name.end(), '`'), name.end());
        if (!name.empty() && name != "name") out.insert(name);
    }
    return out;
}

// CHECK (check.h) takes no message, so a failed check here prints its own line and counts itself
// the way CHECK does. A passing run prints nothing.
void fail(const std::string& what) {
    ++g_failures;
    std::printf("  %s\n", what.c_str());
}

std::string num(double v) {
    char b[64];
    std::snprintf(b, sizeof b, "%g", v);
    return b;
}

std::string boolStr(bool v) { return v ? "true" : "false"; }

}  // namespace

TEST(parameters_md_matches_the_plugin_parameters) {
    const std::string source = PCM_SOURCE_DIR "/docs/parameters.md";
    const auto doc = rows(source);
    if (doc.empty()) fail("docs/parameters.md has no parameter rows");
    Inst a(false);
    if (!a.params) {
        fail("the plugin reports no parameters");
        return;
    }
    const uint32_t count = a.params->count(a.p);
    if (count == 0) fail("the plugin reports no parameters");

    std::vector<clap_param_info_t> info(count);
    for (uint32_t i = 0; i < count; ++i)
        if (!a.params->get_info(a.p, i, &info[i]))
            fail("parameter index " + std::to_string(i) + ": get_info failed");

    // Every id in exactly one row, and every row names an id the plugin has.
    std::set<uint32_t> docIds;
    for (const auto& r : doc) {
        for (const uint32_t id : r.ids) {
            if (!docIds.insert(id).second) fail("doc row id " + std::to_string(id) + " is listed twice");
            bool has = false;
            for (uint32_t i = 0; i < count; ++i) has = has || info[i].id == id;
            if (!has) fail("doc row id " + std::to_string(id) + ": the plugin has no such parameter");
        }
    }
    for (uint32_t i = 0; i < count; ++i)
        if (docIds.count(info[i].id) != 1)
            fail("parameter " + std::to_string(info[i].id) + " (" + info[i].name + "): no row in docs/parameters.md");

    // The patch-text keys, in PARAMS index order (id 26, the read-only shed count, has none; id 65, Model, is dynamic).
    const std::vector<std::string> keys = paramKeys(readAll(PCM_SOURCE_DIR "/crates/sampler-clap/src/params.rs"));
    if (keys.size() != size_t(count - 2)) {
        std::string which;
        for (uint32_t i = 0; i < count; ++i) {
            if (info[i].id == 26 || info[i].id == 65) continue;
            const uint32_t k = (info[i].id > 65 ? info[i].id - 2 : info[i].id > 26 ? info[i].id - 1 : info[i].id);
            if (k >= keys.size()) {
                which = "parameter " + std::to_string(info[i].id) + " (" + info[i].name + ")";
                break;
            }
        }
        fail("the source's PARAMS has " + std::to_string(keys.size()) + " keys, the plugin has " + std::to_string(count) + " parameters (id 26 has none, id 65 is Model)" + (which.empty() ? "" : "; first without a key: " + which));
    }

    // The modulatable ids, from the doc's sentence ("the box destinations (ids 14-24, 59-60) are
    // also modulatable").
    std::set<uint32_t> modulatable;
    const std::string text = readAll(source);
    const size_t mod = text.find("modulatable");
    if (mod != std::string::npos) {
        const size_t ids = text.rfind("ids ", mod);
        if (ids != std::string::npos) {
            const size_t stop = text.find(')', ids);
            if (stop != std::string::npos) {
                std::vector<uint32_t> v;
                if (parseIds(text.substr(ids + 4, stop - ids - 4), v)) modulatable.insert(v.begin(), v.end());
            }
        }
    }
    if (modulatable.empty())
        fail(mod == std::string::npos ? "the doc has no \"modulatable\" sentence naming the ids"
                                      : "the doc's \"modulatable\" sentence has no id list the test can read");

    for (uint32_t i = 0; i < count; ++i) {
        const clap_param_info_t& p = info[i];
        const Row* row = nullptr;
        for (const auto& r : doc) for (const uint32_t id : r.ids) if (id == p.id) row = &r;
        if (!row) {
            fail("parameter " + std::to_string(p.id) + " (" + p.name + "): no row in docs/parameters.md");
            continue;
        }
        const std::string name = "parameter " + std::to_string(p.id) + " (" + p.name + ")";
        if (std::strcmp(p.name, rowName(*row, p.id).c_str()) != 0)
            fail(name + ": name: plugin '" + p.name + "' vs doc '" + rowName(*row, p.id) + "'");
        if (p.id == 26) {
            if (row->cells[2] != "(none)")
                fail(name + ": key: plugin '(none)' vs doc '" + row->cells[2] + "'");
        } else if (p.id == 65) {
            if (row->cells[2] != "model")
                fail(name + ": key: plugin 'model' vs doc '" + row->cells[2] + "'");
        } else {
            const uint32_t k = p.id > 65 ? p.id - 2 : p.id > 26 ? p.id - 1 : p.id;
            if (k >= keys.size())
                fail(name + ": key: no patch-text key in the source");
            else if (rowKey(*row, p.id) != keys[k])
                fail(name + ": key: plugin '" + keys[k] + "' vs doc '" + rowKey(*row, p.id) + "'");
        }
        Range range;
        if (!parseRange(row->cells[3], range)) {
            fail(name + ": range: doc cell '" + row->cells[3] + "' is not a range");
        } else {
            if (p.min_value != range.min)
                fail(name + ": min: plugin '" + num(p.min_value) + "' vs doc '" + num(range.min) + "'");
            if (!range.dynamicMax && p.max_value != range.max)
                fail(name + ": max: plugin '" + num(p.max_value) + "' vs doc '" + num(range.max) + "'");
            if (range.dynamicMax && p.max_value < range.min)
                fail(name + ": max: plugin '" + num(p.max_value) + "' is below min '" + num(range.min) + "'");
            if (bool(p.flags & CLAP_PARAM_IS_STEPPED) != range.stepped)
                fail(name + ": stepped: plugin '" + boolStr(p.flags & CLAP_PARAM_IS_STEPPED) + "' vs doc '" + boolStr(range.stepped) + "'");
            if (bool(p.flags & CLAP_PARAM_IS_READONLY) != range.readOnly)
                fail(name + ": read-only: plugin '" + boolStr(p.flags & CLAP_PARAM_IS_READONLY) + "' vs doc '" + boolStr(range.readOnly) + "'");
        }
        double def = 0;
        if (number(row->cells[4], def) && p.default_value != def)
            fail(name + ": default: plugin '" + num(p.default_value) + "' vs doc '" + num(def) + "'");
        if (bool(p.flags & CLAP_PARAM_IS_MODULATABLE) != (modulatable.count(p.id) == 1))
            fail(name + ": modulatable: plugin '" + boolStr(p.flags & CLAP_PARAM_IS_MODULATABLE) + "' vs doc '" + boolStr(modulatable.count(p.id) == 1) + "'");
    }
}

TEST(hidden_settings_md_matches_the_environment) {
    std::set<std::string> env = envNames(PCM_SOURCE_DIR "/crates/sampler-clap/src");
    // Read by oscairn-sample-io (in oscairn/samplepack).
    env.insert("OSCAIRN_SAMPLER_TRACE");
    const std::set<std::string> doc = hiddenNames(PCM_SOURCE_DIR "/docs/parameters.md");
    if (env.empty()) fail("no OSCAIRN_SAMPLER_* name found in the crates' src");
    for (const auto& n : env)
        if (doc.count(n) != 1) fail("hidden setting " + n + ": in the source, not in docs/parameters.md");
    for (const auto& n : doc)
        if (env.count(n) != 1) fail("hidden setting " + n + ": in docs/parameters.md, not in the source");
}

// Layouts/sampler.json and Layouts/sampler-compact.json are version 2 oscairn.layout files and name only
// parameters the plugin reports (not the read-only shed count).
TEST(layout_names_real_parameters) {
    Inst a(false);
    std::set<uint32_t> ids;
    std::set<uint32_t> readOnly;
    const uint32_t count = a.params ? a.params->count(a.p) : 0;
    for (uint32_t i = 0; i < count; ++i) {
        clap_param_info_t p{};
        a.params->get_info(a.p, i, &p);
        ids.insert(p.id);
        if (p.flags & CLAP_PARAM_IS_READONLY) readOnly.insert(p.id);
    }
    if (ids.empty()) fail("the plugin reports no parameters");
    for (const char* file : {"Layouts/sampler.json", "Layouts/sampler-compact.json"}) {
        const std::string layoutText = readAll(std::string(PCM_SOURCE_DIR "/") + file);
        std::istringstream in(layoutText);
        std::string line;
        int header = 0, pages = 0, pickers = 0, widgets = 0;
        while (std::getline(in, line)) {
            line = trim(line);
            if (line == "\"format\": \"oscairn.layout\"," || line == "\"version\": 2,") ++header;
            if (line == "\"element\": \"item-picker\",") ++pickers;
            if (line == "\"element\": \"widget\",") ++widgets;
            if (line.rfind("\"title\": \"", 0) == 0) ++pages;
            else if (line.rfind("\"id\": ", 0) == 0 && line.rfind("\"id\": \"", 0) != 0) {
                const uint32_t id = uint32_t(std::strtoul(line.c_str() + 6, nullptr, 10));
                if (!ids.count(id)) fail(std::string(file) + " names parameter " + std::to_string(id) + ", which the plugin lacks");
                if (readOnly.count(id)) fail(std::string(file) + " names the read-only parameter " + std::to_string(id));
            }
        }
        if (header != 2) fail(std::string(file) + ": format oscairn.layout, version 2");
        if (pages != 5) fail(std::string(file) + " has " + std::to_string(pages) + " pages, expected 5");
        if (pickers != 1) fail(std::string(file) + " has " + std::to_string(pickers) + " item-picker, expected 1");
        if (widgets != 3) fail(std::string(file) + " has " + std::to_string(widgets) + " widget, expected 3");
        if (layoutText.find("\"type\": \"org.oscairn.sampler.model\"") == std::string::npos)
            fail(std::string(file) + " item-picker does not name org.oscairn.sampler.model");
    }
}

TEST(widget_data_elements_feed) {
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
    Inst a(false);
    const auto* wd = static_cast<const WidgetData*>(a.p->get_extension(a.p, "oscairn.widget-data/draft-1"));
    CHECK(wd != nullptr);
    CHECK(wd->feed_count != nullptr && wd->feed != nullptr && wd->feed_read != nullptr);
    CHECK(wd->feed_count(a.p) == 1);
    FeedInfo info{};
    CHECK(wd->feed(a.p, 0, &info));
    CHECK(std::string(info.name) == "elements");
    CHECK(info.max_length == 4 + 32 * 12);
    CHECK(info.follows == 0);
    std::vector<float> buf(info.max_length, -1.0f);
    CHECK(wd->feed_read(a.p, info.id, buf.data(), uint32_t(buf.size())) == info.max_length);
    if (buf[3] > 0.5f) {
        CHECK(buf[0] >= 1.0f && buf[4] == 1.0f);
        CHECK(buf[5] >= 0.0f && buf[5] <= buf[6] && buf[6] <= 127.0f);
        CHECK(buf[7] >= 1.0f && buf[7] <= buf[8] && buf[8] <= 127.0f);
    } else {
        CHECK(buf[0] == 0.0f);
    }
    CHECK(wd->feed_read(a.p, 999, buf.data(), uint32_t(buf.size())) == 0);
}
