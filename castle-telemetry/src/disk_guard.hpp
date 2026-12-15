#pragma once
#include <cstdint>

namespace ct {
// The reserve is a stop threshold, never a maximum recording size. A little
// extra room lets the worker drain in-flight records and seal the container.
struct DiskGuard {
    static constexpr uint64_t MiB=1024ull*1024;
    static constexpr uint64_t Reserve=1024*MiB;
    static constexpr uint64_t Drain=8*MiB;
    uint64_t last_time=0,last_bytes=0;
    bool stopped=false;
    bool due(uint64_t now,uint64_t frequency,uint64_t bytes) const {
        return now-last_time>=frequency || bytes-last_bytes>=4*MiB;
    }
    bool sample(bool ok,uint64_t available,uint64_t now,uint64_t bytes){
        last_time=now;last_bytes=bytes;
        if(!ok||available<Reserve+Drain)stopped=true;
        return !stopped;
    }
    static bool can_copy(uint64_t available,uint64_t recording){
        return available>=Reserve && recording<=available-Reserve;
    }
};
}
