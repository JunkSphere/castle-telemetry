// Windows integration test for the recorder's file handles, helper pipe and
// JSONL chunks. The child is a copy of this test, using synthetic bytes only.
#include "../src/artwork.hpp"
#include "ct_release.h"
#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <utility>

namespace fs = std::filesystem;
namespace {
using Rows = std::vector<std::string>;

void check(bool ok, const char* what) {
    if (!ok) throw std::runtime_error(what);
}

// The marker stands in for a fingerprint. Include bytes a text stream would
// truncate or translate, and vary the size when replacing the same movie.
std::string fixture(char marker) {
    return marker + std::string("\0\r\n\x1a", 4) + (marker == 'c' ? "v2" : "");
}

bool digest(const wchar_t* path, char* out) {
    char marker;
    if (!std::ifstream(fs::path(path), std::ios::binary).get(marker)) return false;
    std::memset(out, marker, 64);
    out[64] = 0;
    return true;
}

std::string reply(char marker) {
    std::string data = std::string(64, marker) + std::string(64, '5') + std::string(64, '6');
    if (marker == 'b') {
        // Larger than the pipe and two log rows, with distinct boundaries.
        data.append(65536 - data.size(), '1');
        data.append(65536, '2');
    }
    return data + "ab";
}

int child(bool main_movie) {
    char input[32]{};
    DWORD n = 0;
    if (!ReadFile(GetStdHandle(STD_INPUT_HANDLE), input, sizeof(input), &n, nullptr)
        || !n || std::string(input, n) != fixture(input[0])) return 10;
    if (main_movie != (input[0] == 'a' || input[0] == 'c')) return 13;
    if (input[0] == '0') return 20; // No identifiable gameplay block, empty pipe.
    auto data = reply(input[0] == 'd' ? 'a' : input[0]); // Wrong PAK.
    if (input[0] == 'e') data.back() = '"'; // Must never reach the JSON writer.
    DWORD written = 0;
    if (!WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), data.data(), DWORD(data.size()), &written, nullptr)
        || written != data.size()) return 11;
    if (input[0] == '1') return 20; // A partial response is still a helper failure.
    return input[0] == 'f' ? 12 : 0;
}

Rows collect(ct::ScriptCapture& scripts, bool closing = false) {
    Rows rows;
    const auto deadline = GetTickCount64() + 15000;
    while (scripts.pending()) {
        check(GetTickCount64() < deadline, "Script queue did not drain");
        std::string row;
        if (scripts.poll(row, closing)) {
            check(!row.empty() && row.back() == '\n' && std::count(row.begin(), row.end(), '\n') == 1,
                  "Expected one JSON line");
            rows.push_back(std::move(row));
        } else Sleep(1);
    }
    return rows;
}

void expect_archive(const Rows& rows, const std::string& movie, char marker) {
    const auto expected = reply(marker);
    if (!rows.empty() && rows.front().find("\"script_gap\"") != std::string::npos)
        std::cerr << rows.front();
    check(rows.size() == (expected.size() + 65535) / 65536, "Unexpected archive chunk count");
    for (size_t i = 0; i < rows.size(); ++i) {
        const auto& row = rows[i];
        check(row.find("\"event\":\"script_archive\"") != std::string::npos &&
              row.find("\"movie\":\"" + movie + "\"") != std::string::npos &&
              row.find("\"sha256\":\"" + std::string(64, marker) + "\"") != std::string::npos &&
              row.find("\"part\":" + std::to_string(i)) != std::string::npos &&
              row.find("\"parts\":" + std::to_string(rows.size())) != std::string::npos &&
              row.find("\"data\":\"" + expected.substr(i * 65536, 65536) + "\"") != std::string::npos,
              "Wrong movie, digest or chunk contents");
    }
}

void expect_gap(const Rows& rows, const std::string& reason) {
    check(rows.size() == 1 && rows[0].find("\"event\":\"script_gap\"") != std::string::npos &&
          rows[0].find("\"reason\":\"" + reason + "\"") != std::string::npos &&
          rows[0].find("\"data\":") == std::string::npos, reason.c_str());
}

std::wstring portable_module(const fs::path& root) {
    return (root / "plugins" / (L"castle-telemetry-v" CT_RELEASE_VERSION L".dll")).wstring();
}

// Run the real helper in a disposable game tree. The caller supplies the
// expected fingerprint independently and consumes the unaltered JSON lines.
int verify_movie(const std::wstring& stem, const std::wstring& sha) {
    const bool main_movie = stem == L"main";
    check(main_movie || (stem.rfind(L"level", 0) == 0 && stem.size() > 5 &&
          stem.find_first_not_of(L"0123456789", 5) == std::wstring::npos), "Unknown test movie");
    const std::string name(stem.begin(), stem.end());
    check(sha.size() == 64 && sha.find_first_not_of(L"0123456789abcdef") == std::wstring::npos,
          "Expected a lowercase SHA-256 fingerprint");
    static const std::string expected(sha.begin(), sha.end());
    const auto root = fs::current_path();
    // Exercise both versioned ZIP and installed helper resolution.
    ct::ScriptCapture scripts(main_movie ? portable_module(root)
        : (root / "plugins" / "castle-telemetry.dll").wstring());
    ct::Artwork art(root.wstring() + L"\\", &scripts);
    const auto path = main_movie ? std::string{} : "../" + name + "/" + name + ".swf";
    art.observe(name.c_str(), path.c_str(), [](const wchar_t*, char* out) {
        std::memcpy(out, expected.c_str(), 65);
        return true;
    }, true);
    const auto rows = collect(scripts);
    check(!rows.empty(), "Movie capture produced no records");
    for (const auto& row : rows) {
        if (row.find("\"event\":\"script_archive\"") == std::string::npos) {
            std::cerr << row;
            return 1;
        }
        DWORD written = 0;
        check(WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), row.data(), DWORD(row.size()), &written, nullptr)
              && written == row.size(), "Cannot write script archive");
    }
    return 0;
}

void exercise(const fs::path& root, const fs::path& executable) {
    const auto data = root / "data";
    const auto levels = data / "levels";
    const auto plugins = root / "plugins";
    fs::create_directories(levels);
    fs::create_directory(plugins);
    const auto module = portable_module(root);
    const auto helper = plugins / CT_ARTWORK_HELPER;
    const auto game = root.wstring() + L"\\";
    const auto put = [](const fs::path& path, char marker) {
        std::ofstream file(path, std::ios::binary);
        file.exceptions(std::ios::failbit | std::ios::badbit);
        file << fixture(marker);
    };
    put(data / "main.pak", 'a');
    put(levels / "level14.pak", 'b');
    put(levels / "changed.pak", 'd');
    put(levels / "malformed.pak", 'e');
    put(levels / "error.pak", 'f');
    put(levels / "unidentified.pak", '0');
    put(levels / "partial.pak", '1');
    put(levels / "last.pak", '7');
    {
        ct::ScriptCapture unavailable(module);
        ct::Artwork raw(game, &unavailable);
        raw.observe("main", "", digest, true);
        expect_gap(collect(unavailable), "helper_unavailable");
    }
    fs::copy_file(executable, helper);
    ct::ScriptCapture scripts(module);
    ct::Artwork art(game, &scripts);
    art.observe("main", "", digest);
    check(!scripts.pending(), "Fingerprint-only observation launched a helper");
    art.observe("MAIN", "", digest, true);
    art.observe("main", "", digest, true);
    // A mod manager replaces MAIN before the queued helper is launched.
    // The first visit must still read the original file via its held handle.
    fs::rename(data / "main.pak", data / "original.bak");
    put(data / "main.pak", 'c');
    expect_archive(collect(scripts), "main", 'a');
    art.observe("level14", "../level14/level14.swf", digest, true);
    expect_archive(collect(scripts), "level14", 'b');
    art.observe("level14", "", digest, true);
    check(!scripts.pending(), "Repeated visit queued duplicate code");
    art.observe("main", "", digest, true);
    expect_archive(collect(scripts), "main", 'c');
    for (const auto& [movie, reason] : std::map<std::string, std::string>{
            {"missing", "missing"}, {"changed", "hash_mismatch"},
            {"malformed", "invalid_reply"}, {"error", "helper_failed"},
            {"unidentified", "gameplay_block_not_found"}, {"partial", "helper_failed"}}) {
        art.observe(movie.c_str(), "", digest, true);
        expect_gap(collect(scripts), reason);
    }
    art.observe("last", "", digest, true);
    expect_gap(collect(scripts, true), "incomplete");
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    if (argc == 2 && std::wstring(argv[1]) == L"--capture-main") return child(true);
    if (argc == 2 && std::wstring(argv[1]) == L"--capture-scripts") return child(false);
    try {
        if (argc == 4 && std::wstring(argv[1]) == L"--verify-movie") return verify_movie(argv[2], argv[3]);
        if (argc != 1) return 2;
        const auto root = fs::temp_directory_path() /
            ("Studio script capture " + std::to_string(GetCurrentProcessId()));
        check(fs::create_directory(root), "Could not create test directory");
        struct Cleanup {
            fs::path path;
            ~Cleanup() { std::error_code ec; fs::remove_all(path, ec); }
        } cleanup{root};
        exercise(root, fs::absolute(argv[0]));
        std::cout << "Verified script capture handles, chunks, repeated visits, changed PAKs and gaps.\n";
        return 0;
    } catch (const std::exception& e) {
        std::cerr << "Script capture test failed: " << e.what() << '\n';
        return 1;
    }
}
