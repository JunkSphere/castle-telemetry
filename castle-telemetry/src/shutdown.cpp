#include "shutdown.hpp"
#include "telemetry.hpp"
#include "profile.hpp"
#include "../third_party/minhook/include/MinHook.h"
#include <cstdio>

namespace ct {
std::atomic<bool> normal_exit_seen{false};
std::atomic<uint32_t> normal_exit_code{0};
static HANDLE worker_done;
static std::atomic<DWORD> worker_thread_id{0};
using ProcessExit=void(__cdecl*)(uint32_t);
static ProcessExit original_process_exit;
static void* exit_target;

bool prepare_worker_completion() {
    worker_done=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    return worker_done!=nullptr;
}
void cancel_worker_start() {
    // Only used when CreateThread failed, before any hook can exist.
    CloseHandle(worker_done);worker_done=nullptr;
}
DWORD WINAPI worker_entry(void* argument) {
    worker_thread_id.store(GetCurrentThreadId(),std::memory_order_release);
    DWORD result=worker(argument);
    // worker has closed JSONL and RNG (including every early-return path).
    // Keep the event valid until process exit, including after an early stop.
    SetEvent(worker_done);
    return result;
}
static void __cdecl hook_process_exit(uint32_t code) {
    DWORD saved_error=GetLastError();
    normal_exit_code.store(code,std::memory_order_relaxed);
    normal_exit_seen.store(true,std::memory_order_release);
    enabled.store(false,std::memory_order_release);
    stop_requested.store(true,std::memory_order_release);
    // This hook is the EXE's CRT process-exit tail, before ExitProcess, outside
    // DLL detach. Do not include it in active_hooks: it waits for their drain.
    if(worker_done&&GetCurrentThreadId()!=worker_thread_id.load(std::memory_order_acquire))
        WaitForSingleObject(worker_done,kExitWaitMs);
    // A slow/broken writer must not keep the game alive indefinitely. No file
    // I/O or game memory access here. Forward the original code even on timeout.
    SetLastError(saved_error);
    original_process_exit(code);
}
bool shutdown_create_hook(uintptr_t base,char* error,size_t size) {
    if(!worker_done){snprintf(error,size,"worker_completion_event_missing");return false;}
    exit_target=reinterpret_cast<void*>(base+kProcessExit);
    startup_checkpoint("exit_hook_create_begin",kProcessExit);
    auto status=MH_CreateHook(exit_target,reinterpret_cast<void*>(hook_process_exit),
                              reinterpret_cast<void**>(&original_process_exit));
    if(status!=MH_OK){snprintf(error,size,"exit MH_CreateHook: %s",MH_StatusToString(status));return false;}
    return true;
}
bool shutdown_arm(char* error,size_t size) {
    startup_checkpoint("exit_hook_enable_begin",kProcessExit);
    auto status=MH_EnableHook(exit_target);
    if(status!=MH_OK){snprintf(error,size,"exit MH_EnableHook: %s",MH_StatusToString(status));return false;}
    startup_checkpoint("exit_hook_enable_ok",kExitWaitMs);
    return true;
}
}
