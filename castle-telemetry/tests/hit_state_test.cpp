#include "../src/hit_state.hpp"
#include <cassert>
#include <limits>
using namespace ct;
int main(){
    HitState h;
    hit_field(h,0,{0,Int,100,ReadStatus::Ok},0);
    hit_field(h,1,{0,Int,3,ReadStatus::Ok},0);
    hit_field(h,2,Value{},0);
    hit_field(h,3,{0,Bool,1,ReadStatus::Fault},0);
    hit_field(h,8,{20,Clip,0,ReadStatus::Ok},20);
    hit_field(h,9,{30,Clip,0,ReadStatus::Ok},20);
    hit_field(h,11,{0,Bool,1,ReadStatus::Ok},0);
    float v=-17.25f;uint32_t bits;std::memcpy(&bits,&v,4);
    hit_field(h,14,{0,Float,bits,ReadStatus::Ok},0);
    hit_field(h,15,{0,Float,0x7fc00000,ReadStatus::Ok},0);
    auto j=hit_json(h);
    assert(j.find("\"punch_group\":100,\"punch_num\":3")!=std::string::npos);
    assert(j.find("\"owner_is_target\":1,\"victim_is_target\":0")!=std::string::npos);
    assert(j.find("\"body_y\":-17.25")!=std::string::npos);
    assert(h.absent==4&&h.value[11]==1&&!(h.known&(1u<<15)));
    assert(j.find("nan")==std::string::npos);
}
