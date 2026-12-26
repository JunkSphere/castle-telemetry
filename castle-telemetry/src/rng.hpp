#pragma once
#include "rng_core.hpp"
#include <atomic>
namespace ct {
class LogSink;
struct RngCounters {
    std::atomic<uint64_t> records{0},dropped{0},draws{0},calls{0},seeds{0};
    std::atomic<uint64_t> samples{0},sample_qpc{0},sample_max_qpc{0};
    std::atomic<uint32_t> read_faults{0},overlaps{0},file_errors{0},descriptor_mismatches{0};
    std::atomic<uint32_t> initialization_observations{0};
};
extern RngCounters rng_counters;
RngOrigin rng_origin(Addr vm=0);
void observe_rng_site(const RngOrigin& origin,uint64_t id,uint64_t stamp,
                      Addr vm,Addr state,Addr function,Addr opcode);
bool rng_prepare(uintptr_t base,const wchar_t* path,LogSink* sink=nullptr);
bool rng_create_hooks(char* error,size_t capacity);
unsigned rng_drain(unsigned limit=4096);
bool rng_flush();
void rng_finish(bool callbacks_complete);
void rng_tick(const RngOrigin& origin,bool begin,bool boundary);
}
