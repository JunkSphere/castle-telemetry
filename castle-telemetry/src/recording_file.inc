// Use the session header's UTC instant for every attempt, even across midnight.
// CREATE_NEW reserves the name atomically when two sessions start together.
static HANDLE create_recording(const std::wstring& directory,bool demo,const FILETIME& started,std::wstring& path) {
    SYSTEMTIME utc{};
    if(!FileTimeToSystemTime(&started,&utc))return INVALID_HANDLE_VALUE;
    wchar_t stamp[20];
    if(std::swprintf(stamp,20,L"%02d-%02d-%02d_%02d-%02d-%04d",
        utc.wHour,utc.wMinute,utc.wSecond,utc.wDay,utc.wMonth,utc.wYear)!=19)return INVALID_HANDLE_VALUE;
    const auto base=directory+L"\\"+stamp;
    for(unsigned number=1;number<=999;++number){
        path=base;
        if(number>1)path+=L"-"+std::to_wstring(number);
        path+=demo?L".cctdemo":L".cctlog";
        const HANDLE h=CreateFileW(path.c_str(),GENERIC_WRITE,FILE_SHARE_READ,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(h!=INVALID_HANDLE_VALUE)return h;
        const auto error=GetLastError();
        if(error!=ERROR_FILE_EXISTS&&error!=ERROR_ALREADY_EXISTS)break;
    }
    return INVALID_HANDLE_VALUE;
}
