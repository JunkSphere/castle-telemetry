#include "../src/hit_state.hpp"
#include <cassert>
#include <limits>
using namespace ct;
int main(){
    uint8_t bytes[0x200]{};
    Memory memory{bytes,[](void* p,Addr a,void* out,size_t size){
        if(a<0x10000||uint64_t(a)+size>0x10200)return false;
        std::memcpy(out,static_cast<const uint8_t*>(p)+(a-0x10000),size);return true;
    }};
    Value owner{0x10000,Clip,0,ReadStatus::Ok};
    assert(owner_member(memory,owner,99).status==ReadStatus::Missing);
    assert(owner_member(memory,owner,0).status==ReadStatus::Unsupported);
    assert(owner_member(memory,{},99).status==ReadStatus::Unsupported);
    owner.object=0x12000;
    assert(owner_member(memory,owner,99).status==ReadStatus::Fault);
    owner.status=ReadStatus::Fault;
    assert(owner_member(memory,owner,99).status==ReadStatus::Fault);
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
    hit_field(h,26,{0,Int,19,ReadStatus::Ok},0);
    hit_field(h,27,{0,Bool,1,ReadStatus::Ok},0);
    assert(hit_json(h).find("\"geyser_z\":19,\"geyser_proof\":1")!=std::string::npos);
    hit_field(h,28,{0,Int,101,ReadStatus::Ok},0);
    hit_field(h,29,{0,Float,bits,ReadStatus::Ok},0);
    assert(hit_json(h).find("\"x\":101,\"y\":-17.25")!=std::string::npos);
    HitState unknown;
    hit_field(unknown,26,{0,Undefined,0,ReadStatus::Fault},0);
    assert(unknown.known==0&&unknown.absent==0);
    HitState absent;
    hit_field(absent,26,Value{},0);
    hit_field(absent,27,Value{},0);
    assert(absent.known==0&&absent.absent==((1u<<26)|(1u<<27)));
    assert(hit_json(absent).find("\"geyser_z\":null,\"geyser_proof\":null")!=std::string::npos);
}
