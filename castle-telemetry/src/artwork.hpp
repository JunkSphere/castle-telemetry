#pragma once
#include <windows.h>
#include <map>
#include <string>
#include <vector>

namespace ct {
// Called by the single startup worker. The optional check runs in a
// separate process with no recording path or other game arguments.
void check_updates_at_start(const std::wstring& plugins,const std::wstring& host);

// The worker owns this for one recording. No file lookup in game callbacks.
class Artwork {
    std::wstring helper_, root_;
    std::map<std::wstring, std::vector<std::wstring>> files_;
    struct Stamp { FILETIME time{}; DWORD size=0; std::string hash; };
    std::map<std::wstring, Stamp> stamps_;
    std::map<std::wstring, std::string> reported_;
    size_t entries_=0;
    bool indexed_=false, limited_=false;
    void index(const std::wstring& dir,unsigned depth);
public:
    void configure(const std::wstring& plugins,const std::wstring& game,const std::wstring& ini);
    // Only controls the exit helper. Studio also needs fingerprints for raw recordings.
    bool enabled() const {return !helper_.empty();}
    // Returns a SHA-256 or a status word, empty if unchanged since last report.
    std::string observe(const char* scene,const char* level_path,bool (*digest)(const wchar_t*,char*));
    void finish(const std::wstring& capture,bool normal,bool complete) const;
};
}
