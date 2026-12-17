#include "artwork.hpp"
#include "ct_release.h"
#include <algorithm>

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
// Setup keeps the helper out of the game loader's plugins directory.
// Portable installations still keep the pair together. Neither path comes
// from a preference, the process working directory or a script.
static std::wstring matching_helper(const std::wstring& plugins) {
    if(plugins.empty() || plugins.find_last_of(L"\\/")!=plugins.size()-1)return {};
    auto regular=[](const std::wstring& file){
        const DWORD a=GetFileAttributesW(file.c_str());
        return a!=INVALID_FILE_ATTRIBUTES&&!(a&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT));
    };
    const auto dir=plugins.substr(0,plugins.size()-1);
    const auto slash=dir.find_last_of(L"\\/");
    if(slash!=std::wstring::npos && folded(dir.substr(slash+1))==L"plugins"){
        const auto folder=dir.substr(0,slash+1)+L"CastleTelemetry";
        const DWORD a=GetFileAttributesW(folder.c_str());
        if(a!=INVALID_FILE_ATTRIBUTES&&(a&FILE_ATTRIBUTE_DIRECTORY)&&!(a&FILE_ATTRIBUTE_REPARSE_POINT)){
            const auto installed=folder+L"\\"+CT_ARTWORK_HELPER;
            if(regular(installed))return installed;
        }
    }
    const auto portable=plugins+CT_ARTWORK_HELPER;
    return regular(portable)?portable:std::wstring{};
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
    if(!scene[0])return {};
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

static bool local_path(const std::wstring& path) {
    const size_t i=path.compare(0,4,L"\\\\?\\")==0?4:0;
    if(path.size()<i+3)return false;
    const wchar_t drive=path[i];
    return ((drive>=L'A'&&drive<=L'Z')||(drive>=L'a'&&drive<=L'z'))&&
           path[i+1]==L':'&&(path[i+2]==L'\\'||path[i+2]==L'/')&&
           path.find(L':',i+2)==std::wstring::npos&&path.find(L'"')==std::wstring::npos;
}
// Each feature has its own opt-in. The DLL only checks for a regular file.
// No preference contents become part of the command or select the helper.
static bool studio_preference(const wchar_t* name) {
    const DWORD size=GetEnvironmentVariableW(L"LOCALAPPDATA",nullptr,0);
    if(!size)return false;
    std::wstring path(size,L'\0');
    const DWORD used=GetEnvironmentVariableW(L"LOCALAPPDATA",path.data(),size);
    if(used<3||used>=size)return false;
    path.resize(used);
    if(!local_path(path))return false;
    while(path.back()==L'\\'||path.back()==L'/')path.pop_back();
    path+=L"\\CastleTelemetryStudio\\";
    path+=name;
    const DWORD attr=GetFileAttributesW(path.c_str());
    return attr!=INVALID_FILE_ATTRIBUTES&&!(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT));
}
static void launch_helper(const std::wstring& plugins,const std::wstring& args) {
    if(!local_path(plugins))return;
    const auto exe=matching_helper(plugins);
    if(exe.empty())return;
    auto command=L"\""+exe+L"\" "+args;
    // No shell expansion, handle inheritance or wait for the helper.
    STARTUPINFOW startup{};startup.cb=sizeof(startup);
    PROCESS_INFORMATION proc{};
    if(!CreateProcessW(exe.c_str(),command.data(),nullptr,nullptr,FALSE,
                       CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS,
                       nullptr,nullptr,&startup,&proc))return;
    CloseHandle(proc.hThread);CloseHandle(proc.hProcess);
}
void check_updates_at_start(const std::wstring& plugins,const std::wstring& host) {
    if(folded(host)==L"castle.exe"&&studio_preference(L"game-update-check.enabled"))
        launch_helper(plugins,L"--check-updates");
}
void cache_art_on_exit(const std::wstring& plugins,const std::wstring& host,const std::wstring& log) {
    if(folded(host)!=L"castle.exe"||!studio_preference(L"cache-art-on-exit.json"))return;
    if(!local_path(log))return;
    const auto ext=log.find_last_of(L'.');
    if(ext==std::wstring::npos)return;
    const auto suffix=log.substr(ext);
    if(suffix!=L".cctlog"&&suffix!=L".cctdemo")return;
    const DWORD attr=GetFileAttributesW(log.c_str());
    if(attr==INVALID_FILE_ATTRIBUTES||(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)))return;
    launch_helper(plugins,L"--cache-on-exit \""+log+L"\"");
}
}
