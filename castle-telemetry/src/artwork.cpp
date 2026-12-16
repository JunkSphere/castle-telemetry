#include "artwork.hpp"
#include "ct_release.h"
#ifdef _WIN32
#include <shellapi.h>
#endif
#include <algorithm>
#include <cstdio>
#include <cwchar>

namespace ct {
static std::wstring folded(std::wstring s) {
    for(auto& ch:s)if(ch>=L'A'&&ch<=L'Z')ch+=L'a'-L'A';
    return s;
}
static std::wstring as_name(const char* text) {
    // The JSON writer maps each script byte directly to a Unicode code point.
    std::wstring out;
    while(*text)out.push_back(static_cast<unsigned char>(*text++));
    return folded(out);
}
// Never search PATH or run an older helper from the same folder.
static std::wstring matching_helper(const std::wstring& plugins) {
    if(plugins.empty() || plugins.find_last_of(L"\\/")!=plugins.size()-1)return {};
    const std::wstring file=plugins+CT_ARTWORK_HELPER;
    const DWORD a=GetFileAttributesW(file.c_str());
    if(a==INVALID_FILE_ATTRIBUTES||(a&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)))return {};
    return file;
}
void Artwork::configure(const std::wstring& plugins,const std::wstring& game,const std::wstring& ini) {
    if(!GetPrivateProfileIntW(L"telemetry",L"auto_artwork",1,ini.c_str()))return;
    helper_=matching_helper(plugins);
    if(helper_.empty())return;
    root_=game+L"data";
}
void Artwork::index(const std::wstring& dir,unsigned depth) {
    if(limited_)return;
    DWORD attr=GetFileAttributesW(dir.c_str());
    if(attr==INVALID_FILE_ATTRIBUTES||(attr&FILE_ATTRIBUTE_REPARSE_POINT))return;
    WIN32_FIND_DATAW data{};
    HANDLE h=FindFirstFileW((dir+L"\\*").c_str(),&data);
    if(h==INVALID_HANDLE_VALUE)return;
    do {
        if(++entries_>80000){limited_=true;break;}
        if(data.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT)continue;
        const std::wstring name=folded(data.cFileName);
        if(name==L"."||name==L"..")continue;
        if(data.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY) {
            if(depth<8 && (depth||name==L"game"||name==L"levels"||name==L"maps"))
                index(dir+L"\\"+data.cFileName,depth+1);
            if(limited_)break;
        } else if(name.size()>4 && name.substr(name.size()-4)==L".pak") {
            files_[name.substr(0,name.size()-4)].push_back(dir+L"\\"+data.cFileName);
        }
    } while(FindNextFileW(h,&data));
    FindClose(h);
}
std::string Artwork::observe(const char* scene,const char* level_path,bool (*digest)(const wchar_t*,char*)) {
    if(!enabled()||!scene[0])return {};
    const auto key=as_name(scene);
    if(!indexed_){index(root_,0);indexed_=true;}
    const auto found=files_.find(key);
    auto report=[&](const std::string& v){
        auto& last=reported_[key];if(v==last)return std::string{};
        last=v;return v;
    };
    if(limited_)return report("unreadable");
    if(found==files_.end())return report("missing");
    const auto& choices=found->second;
    const std::wstring* selected=nullptr;
    if(choices.size()==1)selected=&choices.front();
    else{
        // Match a script folder as a complete component only. Script paths
        // never become file paths or command arguments.
        auto path=as_name(level_path);
        std::replace(path.begin(),path.end(),L'/',L'\\');
        // For ../name/name.swf the game's loader formats levels\\%s.pak
        // when the name contains "level". A nested backup of that name is
        // not the requested file. Compare only with pre-indexed entries.
        if(key.find(L"level")!=std::wstring::npos && path==L"..\\"+key+L"\\"+key+L".swf"){
            const auto direct=L"\\levels\\"+key+L".pak";
            for(const auto& file:choices)if(folded(file.substr(root_.size()))==direct){
                if(selected)return report("ambiguous");
                selected=&file;
            }
        }
        const auto slash=path.find_last_of(L'\\');
        if(slash!=std::wstring::npos)path.resize(slash);else path.clear();
        while(!selected && !path.empty()){
            const auto cut=path.find_last_of(L'\\');
            const auto folder=path.substr(cut==std::wstring::npos?0:cut+1);
            if(!folder.empty()&&folder!=L".."&&folder!=L"."&&folder!=key) {
                for(auto& file:choices)if(folded(file.substr(root_.size())).find(L"\\"+folder+L"\\")!=std::wstring::npos) {
                    if(selected)return report("ambiguous");
                    selected=&file;
                }
                break;
            }
            if(cut==std::wstring::npos)break;
            path.resize(cut);
        }
    }
    if(!selected)return report("ambiguous");
    WIN32_FILE_ATTRIBUTE_DATA meta{};
    if(!GetFileAttributesExW(selected->c_str(),GetFileExInfoStandard,&meta) ||
       meta.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT) ||
       meta.nFileSizeHigh||meta.nFileSizeLow>32u*1024*1024)return report("unreadable");
    auto& old=stamps_[*selected];
    if(old.hash.empty()||old.size!=meta.nFileSizeLow||CompareFileTime(&old.time,&meta.ftLastWriteTime)){
        char hash[65]{};
        if(!digest(selected->c_str(),hash))return report("unreadable");
        old={meta.ftLastWriteTime,meta.nFileSizeLow,hash};
    }
    return report(old.hash);
}

// No shell expansion, handle inheritance or wait for the helper.
static DWORD launch(const wchar_t* exe,wchar_t* line) {
    STARTUPINFOW startup{};startup.cb=sizeof(startup);
    PROCESS_INFORMATION proc{};
    if(!CreateProcessW(exe,line,nullptr,nullptr,FALSE,CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS,
                       nullptr,nullptr,&startup,&proc))return GetLastError();
    CloseHandle(proc.hThread);CloseHandle(proc.hProcess);
    return ERROR_SUCCESS;
}
// Studio controls this per-user preference. Read only the file attributes.
// Its contents and location never select the helper or its arguments.
static bool startup_preference() {
    const DWORD size=GetEnvironmentVariableW(L"LOCALAPPDATA",nullptr,0);
    if(!size)return false;
    std::wstring path(size,L'\0');
    const DWORD used=GetEnvironmentVariableW(L"LOCALAPPDATA",path.data(),size);
    if(used<3||used>=size)return false;
    path.resize(used);
    const wchar_t drive=path.front();
    if(!((drive>=L'A'&&drive<=L'Z')||(drive>=L'a'&&drive<=L'z'))||
       path[1]!=L':'||(path[2]!=L'\\'&&path[2]!=L'/')||
       path.find(L':',2)!=std::wstring::npos)return false;
    while(path.back()==L'\\'||path.back()==L'/')path.pop_back();
    path+=L"\\CastleTelemetryStudio\\game-update-check.enabled";
    const DWORD attr=GetFileAttributesW(path.c_str());
    return attr!=INVALID_FILE_ATTRIBUTES&&!(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT));
}
static bool startup_option() {
    int count=0;
    auto args=CommandLineToArgvW(GetCommandLineW(),&count);
    if(!args)return false;
    bool requested=false;
    for(int i=1;i<count;++i){
        if(std::wcscmp(args[i],L"-cct-check-updates")==0){requested=true;break;}
    }
    LocalFree(args);
    return requested;
}
void check_updates_at_start(const std::wstring& plugins,const std::wstring& host) {
    if(folded(host)!=L"castle.exe")return;
    if(!startup_option()&&!startup_preference())return;
    const auto exe=matching_helper(plugins);
    if(exe.empty())return;
    auto command=L"\""+exe+L"\" --check-updates";
    // Optional notices are independent of the recording and its log.
    launch(exe.c_str(),command.data());
}

// Internal, non-exported ABI used by the compiled launch regression test.
// Only the final, closed session is passed. No shell or inherited handles.
extern "C" __declspec(noinline) DWORD ct_finish_artwork(const wchar_t* exe,wchar_t* line,
                                                      bool normal,bool complete) {
    if(!normal||!complete||!exe||!*exe)return ERROR_SUCCESS;
    return launch(exe,line);
}
void Artwork::finish(const std::wstring& capture,bool normal,bool complete) const {
    if(!enabled()||!normal||!complete)return;
    auto command=L"\""+helper_+L"\" --finish \""+capture+L"\"";
    const DWORD error=ct_finish_artwork(helper_.c_str(),command.data(),normal,complete);
    if(error){
        auto name=capture+L".artwork-error.txt";
        HANDLE file=CreateFileW(name.c_str(),GENERIC_WRITE,FILE_SHARE_READ,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(file!=INVALID_HANDLE_VALUE) {
            char message[256];
            int size=snprintf(message,sizeof(message),"Artwork helper could not start (Windows error %lu). Open the raw recording in Studio and choose Auto artwork.\r\n",error);
            DWORD written=0;
            if(size>0&&size<int(sizeof(message)))WriteFile(file,message,DWORD(size),&written,nullptr);
            CloseHandle(file);
        }
    }
}
}
