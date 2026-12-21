#pragma once
#include <windows.h>
#include <map>
#include <string>
#include <vector>
#ifdef _WIN32
#include <deque>
#include <set>
#endif

namespace ct {
// Called by the single startup worker. The optional check runs in a
// separate process with no recording path or other game arguments.
void check_updates_at_start(const std::wstring& module,const std::wstring& host);
// Writer only, after a successful normal close. The helper owns all cache work.
void cache_art_on_exit(const std::wstring& module,const std::wstring& host,const std::wstring& log);

class ScriptCapture;
#ifdef _WIN32
// One optional helper at a time. The recorder writer owns the queue, reads
// available bytes without waiting and writes each completed archive itself.
class ScriptCapture {
    struct Handle {
        HANDLE value=nullptr;
        Handle()=default;
        Handle(const Handle&)=delete;
        Handle& operator=(const Handle&)=delete;
        ~Handle(){reset();}
        explicit operator bool()const{return value&&value!=INVALID_HANDLE_VALUE;}
        void reset(){if(*this)CloseHandle(value);value=nullptr;}
    };
    struct Job {
        std::string movie,hash;
        Handle source;
        const char* error=nullptr;
    };
    const std::wstring module_;
    std::set<std::pair<std::wstring,std::string>> seen_;
    std::deque<Job> jobs_;
    Handle process_,pipe_;
    ULONGLONG deadline_=0;
    std::string reply_;
    size_t total_=0,offset_=0;
    bool ready_=false,limited_=false;
    friend class Artwork;
    void request(const std::wstring& key,const std::wstring* path,const std::string& evidence);
    bool launch(Job& job);
    void receive(Job& job);
    void finish();
public:
    explicit ScriptCapture(const std::wstring& module):module_(module){}
    ~ScriptCapture(){if(process_)finish();} // Also cancel the child after a writer error.
    bool pending()const{return !jobs_.empty();}
    // One complete, newline-terminated JSON record per success. On shutdown
    // cancel unfinished jobs instead of holding the game open.
    bool poll(std::string& row,bool closing=false);
};
#endif

// The worker owns this for one recording. No file lookup in game callbacks.
class Artwork {
    std::wstring root_;
    ScriptCapture* scripts_;
    std::map<std::wstring, std::vector<std::wstring>> files_;
    struct Stamp { FILETIME time{}; DWORD size=0; std::string hash; };
    std::map<std::wstring, Stamp> stamps_;
    std::map<std::wstring, std::string> reported_;
    size_t entries_=0;
    bool indexed_=false, limited_=false;
    void index(const std::wstring& dir,unsigned depth);
public:
    explicit Artwork(const std::wstring& game,ScriptCapture* scripts=nullptr):root_(game+L"data"),scripts_(scripts) {}
    // Returns a SHA-256 or a status word, empty if unchanged since last report.
    std::string observe(const char* scene,const char* level_path,bool (*digest)(const wchar_t*,char*),bool capture=false);
};
}
