#pragma once
#include <windows.h>
#include <atomic>
#include <cstdint>
#include <cstddef>

namespace ct {
constexpr DWORD kExitWaitMs=3000;
extern std::atomic<bool> normal_exit_seen;
extern std::atomic<uint32_t> normal_exit_code;

// Completion event is created before CreateThread. No join happens in DllMain.
bool prepare_worker_completion();
void cancel_worker_start();
DWORD WINAPI worker_entry(void* argument);
bool shutdown_create_hook(uintptr_t base,char* error,size_t size);
// Arm only AFTER the worker's final enabled=true store, so shutdown cannot be
// undone by startup racing with the game's exit thread.
bool shutdown_arm(char* error,size_t size);
}
