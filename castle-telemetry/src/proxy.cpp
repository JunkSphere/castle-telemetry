#include "telemetry.hpp"
#include "shutdown.hpp"
#include <unknwn.h>
static INIT_ONCE input_once=INIT_ONCE_STATIC_INIT;
static HMODULE real_input;
static LONG worker_started;
namespace ct {const char* startup_origin="none";}
// Called only after LoadLibrary returns, or from the DirectInput proxy export.
// The supplied cc-plugins loader calls plugin_init with stdcall and one pointer.
// Pin before starting the worker so no loader can unmap its executing code.
static int start_worker(const char* origin) {
    if(InterlockedCompareExchange(&worker_started,1,0)!=0)return 0;
    HMODULE pinned=nullptr;
    if(!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS|GET_MODULE_HANDLE_EX_FLAG_PIN,
        reinterpret_cast<LPCWSTR>(&ct::worker),&pinned)) {
        InterlockedExchange(&worker_started,0);
        OutputDebugStringW(L"CastleTelemetry: cannot pin module before worker startup\n");return -1;
    }
    if(!ct::prepare_worker_completion()) {
        InterlockedExchange(&worker_started,0);
        OutputDebugStringW(L"CastleTelemetry: cannot create worker completion event\n");return -3;
    }
    ct::startup_origin=origin;
    HANDLE thread=CreateThread(nullptr,0,ct::worker_entry,nullptr,0,nullptr);
    if(!thread){ct::cancel_worker_start();InterlockedExchange(&worker_started,0);OutputDebugStringW(L"CastleTelemetry: cannot start worker\n");return -2;}
    CloseHandle(thread);return 0;
}
extern "C" int WINAPI plugin_init(const void* /* loader-owned context, never retained */) {
    return start_worker("cc_plugins");
}
extern "C" void WINAPI plugin_deinit(const void* /* shutdown context */) {
    // The loader calls this during shutdown. Never wait under its loader lock.
    ct::enabled=false;ct::stop_requested=true;
}
static BOOL CALLBACK load_input(PINIT_ONCE,PVOID,PVOID*) {
    wchar_t p[MAX_PATH];UINT n=GetSystemDirectoryW(p,MAX_PATH);
    if(!n||n>=MAX_PATH-13)return FALSE;
    wcscat_s(p,L"\\dinput8.dll");real_input=LoadLibraryW(p);return real_input!=nullptr;
}
static FARPROC target(const char* name) {
    if(!InitOnceExecuteOnce(&input_once,load_input,nullptr,nullptr))return nullptr;
    return GetProcAddress(real_input,name);
}
extern "C" HRESULT WINAPI DirectInput8Create(HINSTANCE h,DWORD version,REFIID iid,LPVOID* out,LPUNKNOWN outer) {
    using F=HRESULT(WINAPI*)(HINSTANCE,DWORD,REFIID,LPVOID*,LPUNKNOWN);
    auto f=(F)target("DirectInput8Create");HRESULT result=f?f(h,version,iid,out,outer):E_FAIL;
    if(SUCCEEDED(result))start_worker("dinput8_proxy");return result;
}
extern "C" HRESULT WINAPI DllCanUnloadNow(){return S_FALSE;}
extern "C" HRESULT WINAPI DllGetClassObject(REFCLSID cls,REFIID iid,LPVOID* out){
    using F=HRESULT(WINAPI*)(REFCLSID,REFIID,LPVOID*);auto f=(F)target("DllGetClassObject");return f?f(cls,iid,out):E_FAIL;
}
extern "C" HRESULT WINAPI DllRegisterServer(){using F=HRESULT(WINAPI*)();auto f=(F)target("DllRegisterServer");return f?f():E_FAIL;}
extern "C" HRESULT WINAPI DllUnregisterServer(){using F=HRESULT(WINAPI*)();auto f=(F)target("DllUnregisterServer");return f?f():E_FAIL;}
extern "C" void WINAPI CastleTelemetry_Stop(){ct::stop_requested=true;}
BOOL WINAPI DllMain(HINSTANCE module,DWORD reason,LPVOID) {
    if(reason==DLL_PROCESS_ATTACH)ct::self_module=module;
    // No worker on attach: cc-plugins unloads DLLs without a supported init export.
    // Static TLS is used by callbacks. Do not disable TLS thread notifications.
    // No joins, file I/O, hook removal or FreeLibrary during detach/loader lock.
    return TRUE;
}
