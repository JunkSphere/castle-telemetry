// Test-only Win32 substitute for tests/artwork_test.cpp. Never on the plugin's include path.
#pragma once
#include <algorithm>
#include <cassert>
#include <cwchar>
#include <map>
#include <string>
#include <vector>
using DWORD=unsigned long;
using HANDLE=void*;
constexpr DWORD INVALID_FILE_ATTRIBUTES=0xffffffffu, FILE_ATTRIBUTE_DIRECTORY=16, FILE_ATTRIBUTE_REPARSE_POINT=1024,
FILE_ATTRIBUTE_NORMAL=128, FALSE=0, CREATE_NO_WINDOW=0x08000000, BELOW_NORMAL_PRIORITY_CLASS=0x4000,
GetFileExInfoStandard=0;
constexpr HANDLE INVALID_HANDLE_VALUE=nullptr;
struct FILETIME {DWORD tick=0;};
struct WIN32_FILE_ATTRIBUTE_DATA {DWORD dwFileAttributes,nFileSizeHigh,nFileSizeLow;FILETIME ftLastWriteTime;};
struct WIN32_FIND_DATAW {DWORD dwFileAttributes; wchar_t cFileName[260];};
struct STARTUPINFOW {DWORD cb;};
struct PROCESS_INFORMATION {HANDLE hProcess,hThread;};
using Node=std::pair<std::wstring,DWORD>;
inline std::map<std::wstring,std::vector<Node>> tree;
inline std::wstring helper,launched;
inline DWORD tick=1;
inline unsigned launched_count=0;
inline DWORD helper_attr=FILE_ATTRIBUTE_NORMAL;
inline std::wstring local_app_data,update_marker;
inline DWORD marker_attr=INVALID_FILE_ATTRIBUTES;
inline std::wstring cache_marker,closed_log;
inline DWORD cache_attr=INVALID_FILE_ATTRIBUTES,log_attr=FILE_ATTRIBUTE_NORMAL;
inline bool launch_ok=true;
inline unsigned handles_closed=0;
inline DWORD GetEnvironmentVariableW(const wchar_t* name,wchar_t* buf,DWORD size){
    assert(std::wcscmp(name,L"LOCALAPPDATA")==0);
    if(local_app_data.empty())return 0;
    if(size<=local_app_data.size())return local_app_data.size()+1;
    std::wcscpy(buf,local_app_data.c_str());
    return local_app_data.size();
}
inline DWORD GetFileAttributesW(const wchar_t* path){
    if(path==helper)return helper_attr;
    if(path==update_marker)return marker_attr;
    if(path==cache_marker)return cache_attr;
    if(path==closed_log)return log_attr;
    return tree.count(path)?FILE_ATTRIBUTE_DIRECTORY:INVALID_FILE_ATTRIBUTES;
}
struct Directory {std::vector<Node> files;size_t cursor=0;};
inline bool FindNextFileW(HANDLE h,WIN32_FIND_DATAW* data){
    auto d=static_cast<Directory*>(h);
    if(d->cursor>=d->files.size())return false;
    auto& entry=d->files[d->cursor++];
    data->dwFileAttributes=entry.second;
    assert(entry.first.size()<260);
    std::wcscpy(data->cFileName,entry.first.c_str());
    return true;
}
inline HANDLE FindFirstFileW(const wchar_t* glob,WIN32_FIND_DATAW* data){
    std::wstring path(glob);path.resize(path.size()-2);
    assert(tree.count(path));auto* d=new Directory{tree.at(path)};
    assert(FindNextFileW(d,data));return d;
}
inline void FindClose(HANDLE h){delete static_cast<Directory*>(h);}
inline bool GetFileAttributesExW(const wchar_t*,int,WIN32_FILE_ATTRIBUTE_DATA* data){
    *data={FILE_ATTRIBUTE_NORMAL,0,148,{tick}};return true;
}
inline int CompareFileTime(const FILETIME* a,const FILETIME* b){return a->tick!=b->tick;}
inline bool CreateProcessW(const wchar_t* file,const wchar_t* line,void*,void*,int inherit,DWORD flags,
                    void*,void*,STARTUPINFOW*,PROCESS_INFORMATION*) {
    assert(helper==file&&inherit==0&&flags==(CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS));
    assert(line==L"\""+helper+L"\" --check-updates" ||
           line==L"\""+helper+L"\" --cache-on-exit \""+closed_log+L"\"");
    if(!launch_ok)return false;
    launched=line;++launched_count;return true;
}
inline void CloseHandle(HANDLE){++handles_closed;}

