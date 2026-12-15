#include "../src/rng_core.hpp"
#include <cassert>
#include <chrono>
#include <iostream>
#include <memory>
using namespace ct;
int main() {
    assert(keep_boundary(32,false,false,false)&&!keep_boundary(33,false,false,false));
    assert(keep_boundary(33,false,true,false)&&keep_boundary(33,false,false,true));
    assert(keep_boundary(300,false,false,false));
    unsigned aux=0;
    for(uint64_t tick=1;tick<=2667094;++tick){
        aux+=keep_boundary(tick,false,false,false);
        assert(keep_boundary(tick,true,false,false));
    }
    assert(aux==32+2667094/300);
    for(auto pair:{std::pair<uint32_t,uint32_t>{0,0},{0x80000000,0},{0x3f400000,0},{0x3ffeb852,1},
        {0x40dfae14,6},{0xc0333333,0xfffffffe},{0x7fc00000,0x80000000},{0x7f800000,0x80000000},
        {0x4f000000,0x80000000},{0xcf000000,0x80000000},{0x4effffff,0x7fffff80}})
        assert(trunc_float_i32(pair.first)==pair.second);
    uint32_t n=99;assert(rng_primitive_bound({0,Bool,0,255},n)&&n==255);
    assert(!rng_primitive_bound({0,Undefined,0,0},n));assert(!rng_primitive_bound({0,String,0,1},n));
    Ring<RngRecord,4> small;RngRecord r;r.kind=RngKind::RandomN;r.data[19]=0x12345678;
    for(unsigned i=0;i<4;++i){r.seq=i+1;assert(small.push(r));}assert(!small.push(r));
    for(unsigned i=0;i<4;++i){RngRecord out;assert(small.pop(out)&&out.seq==i+1&&out.data[19]==0x12345678);}
    auto queue=std::make_unique<Ring<RngRecord,16384>>();RngRecord out;
    auto start=std::chrono::steady_clock::now();constexpr unsigned count=1000000;uint64_t sum=0;
    for(unsigned i=0;i<count;++i){r.seq=i;assert(queue->push(r));assert(queue->pop(out));sum+=out.seq;}
    auto ns=std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now()-start).count();
    assert(sum==uint64_t(count)*(count-1)/2);
    std::cout<<"PASS: float coercions, boolean byte, absent conversion, RNG record full/wrap/integrity\n"
             <<"Local queue-only microbenchmark: "<<double(ns)/count<<" ns per push/pop pair; excludes Windows hooks, game, file I/O and contention\n";
}
