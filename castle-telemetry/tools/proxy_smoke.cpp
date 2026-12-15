// Run on Windows with the DLL path, optionally prefixed by --plugin.
// This is not the profiled game: expect a disabled/hash-mismatch log.
#define DIRECTINPUT_VERSION 0x0800
#include <windows.h>
#include <dinput.h>
#include <cstdio>
#include <cstring>
#include <cwchar>
int wmain(int argc,wchar_t** argv) {
    bool plugin=argc==3&&wcscmp(argv[1],L"--plugin")==0;
    if(argc!=2&&!plugin){fwprintf(stderr,L"Usage: proxy_smoke.exe [--plugin] FULL_PATH_TO_DLL\n");return 2;}
    HMODULE m=LoadLibraryW(argv[argc-1]);
    if(!m){printf("LoadLibrary failed: %lu\n",GetLastError());return 1;}
    if(plugin) {
        struct Context {HMODULE executable;const char* game_dir;HMODULE plugin;};
        static_assert(sizeof(Context)==12,"Loader ABI is x86");
        using Init=int(WINAPI*)(const Context*);
        using Deinit=void(WINAPI*)(const Context*);
        auto init=(Init)GetProcAddress(m,"plugin_init");
        auto deinit=(Deinit)GetProcAddress(m,"plugin_deinit");
        if(!init||!deinit){puts("Plugin entrypoint missing");return 1;}
        char path[MAX_PATH]{};
        DWORD length=GetModuleFileNameA(nullptr,path,MAX_PATH);
        if(!length||length>=MAX_PATH){puts("Cannot resolve smoke executable path");return 1;}
        char* slash=strrchr(path,'\\');if(slash)slash[1]=0;
        Context context{GetModuleHandleW(nullptr),path,m};
        int first=init(&context),second=init(&context);
        printf("plugin_init=%d; repeated plugin_init=%d\n",first,second);
        Sleep(1500);
        Context shutdown{nullptr,nullptr,m};deinit(&shutdown);
        puts("Inspect telemetry-logs beside proxy_smoke.exe for entry_mode cc_plugins and a hash mismatch.");
        return first==0&&second==0?0:1;
    }
    using Create=HRESULT(WINAPI*)(HINSTANCE,DWORD,REFIID,LPVOID*,LPUNKNOWN);
    auto create=(Create)GetProcAddress(m,"DirectInput8Create");
    if(!create){puts("DirectInput8Create export missing");return 1;}
    IDirectInput8W* input=nullptr;
    HRESULT h=create(GetModuleHandleW(nullptr),DIRECTINPUT_VERSION,IID_IDirectInput8W,(void**)&input,nullptr);
    printf("DirectInput8Create HRESULT=0x%08lx; object=%p\n",(unsigned long)h,(void*)input);
    if(input)input->Release();
    Sleep(1500); // test process only; let the diagnostic writer finish
    puts("Inspect telemetry-logs beside proxy_smoke.exe for disabled: executable_sha256_mismatch_or_unreadable.");
    return SUCCEEDED(h)?0:1;
}
