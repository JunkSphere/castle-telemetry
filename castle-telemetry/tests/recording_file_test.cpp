// Exercise the writer's Win32 calls with a fixed UTC clock and simulated collisions.
#include <cassert>
#include <cwchar>
#include <string>
#include <vector>

using HANDLE=int;
constexpr HANDLE INVALID_HANDLE_VALUE=-1;
constexpr unsigned GENERIC_WRITE=0x40000000, FILE_SHARE_READ=1, CREATE_NEW=1, FILE_ATTRIBUTE_NORMAL=128;
constexpr unsigned ERROR_FILE_EXISTS=80, ERROR_ALREADY_EXISTS=183, ERROR_ACCESS_DENIED=5;
struct SYSTEMTIME { unsigned short wYear,wMonth,wDay,wHour,wMinute,wSecond; };
struct FILETIME { SYSTEMTIME utc; };
static bool FileTimeToSystemTime(const FILETIME* started,SYSTEMTIME* utc){
    *utc=started->utc;
    return true;
}
static std::vector<std::wstring> attempts;
static unsigned collisions=0, error=ERROR_FILE_EXISTS;
static unsigned GetLastError(){return error;}
static HANDLE CreateFileW(const wchar_t* name,unsigned access,unsigned share,void*,unsigned mode,unsigned flags,void*){
    assert(access==GENERIC_WRITE&&share==FILE_SHARE_READ&&mode==CREATE_NEW&&flags==FILE_ATTRIBUTE_NORMAL);
    attempts.emplace_back(name);
    return attempts.size()<=collisions?INVALID_HANDLE_VALUE:1;
}
#include "../src/recording_file.inc"

int main(){
    const std::wstring dir=L"C:\\My logs";
    const FILETIME started{{2026,12,29,19,18,55}};
    std::wstring path;
    assert(create_recording(dir,false,started,path)==1);
    assert(path==dir+L"\\19-18-55_29-12-2026.cctlog"&&attempts.size()==1);
    attempts.clear();
    collisions=2;
    assert(create_recording(dir,true,{{2028,2,3,0,4,7}},path)==1);
    assert(attempts.size()==3&&attempts[0]==dir+L"\\00-04-07_03-02-2028.cctdemo");
    assert(attempts[1]==dir+L"\\00-04-07_03-02-2028-2.cctdemo");
    assert(path==dir+L"\\00-04-07_03-02-2028-3.cctdemo"&&attempts[2]==path);
    attempts.clear();
    collisions=999;
    error=ERROR_ALREADY_EXISTS;
    assert(create_recording(dir,false,started,path)==INVALID_HANDLE_VALUE);
    assert(attempts.size()==999&&attempts.back()==dir+L"\\19-18-55_29-12-2026-999.cctlog");
    attempts.clear();
    error=ERROR_ACCESS_DENIED;
    assert(create_recording(dir,false,started,path)==INVALID_HANDLE_VALUE);
    assert(attempts.size()==1);
}
