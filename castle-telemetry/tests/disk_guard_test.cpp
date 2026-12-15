#include "../src/disk_guard.hpp"
#include <cassert>
#include <iostream>
using ct::DiskGuard;
int main(){
    DiskGuard d;
    const uint64_t threshold=d.Reserve+d.Drain;
    assert(!DiskGuard{}.sample(false,UINT64_MAX,0,0));
    assert(!DiskGuard{}.sample(true,threshold-1,0,0));
    assert(d.sample(true,threshold,5,0));
    assert(!d.due(10,10,d.MiB));
    assert(d.due(15,10,0)&&d.due(6,10,4*d.MiB));
    assert(d.sample(true,threshold+1,15,1ull<<39)); // 512 GiB already written
    assert(!d.sample(true,d.Reserve-1,25,1ull<<39));
    assert(!d.sample(true,UINT64_MAX,26,1ull<<39)); // no gaps from automatic restart
    assert(!d.can_copy(d.Reserve-1,0)&&!d.can_copy(d.Reserve+99,100));
    assert(d.can_copy(d.Reserve+100,100)&&!d.can_copy(6,UINT64_MAX));
    std::cout<<"PASS: preflight, running checks, long files, low disk, no restart and copy reserve\n";
}
