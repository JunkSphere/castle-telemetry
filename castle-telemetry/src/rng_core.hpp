#pragma once
#include "core.hpp"
namespace ct {
enum class RngKind:uint32_t {State=1,Words,Draw,Seed,RandomN,TickBegin,TickEnd,End,StringArg};
enum RngFlag:uint32_t {RngScoped=1,RngReadFault=2,RngConcurrent=4,RngArgOk=8,
    RngResultOk=16,RngBoundKnown=32,RngUndefined=64,RngDescriptorMismatch=128,RngIncomplete=256,
    RngInitializing=512};
enum class RngCheckpoint:uint32_t {Initial=1,Periodic,Reseed,Twist};
// Only thin auxiliary root advances. Never change a context's actual tick.
inline bool keep_boundary(uint64_t tick,bool game,bool indexing,bool full) {
    return game||full||indexing||tick<=32||(tick%300)==0;
}
struct RngOrigin {uint64_t tick=0,parent_call=0;uint32_t context=0;bool scoped=false;};
struct RngRecord {
    uint64_t seq=0,qpc=0,tick=0,call_id=0;
    RngKind kind=RngKind::Draw;uint32_t flags=0,context=0,thread=0;
    uint32_t data[20]{};
};
static_assert(sizeof(RngRecord)==128&&offsetof(RngRecord,data)==48,"RNG disk record layout");
struct RngFileHeader {
    char magic[8];uint32_t version,record_size;uint64_t frequency;
    uint32_t pid,reserved;uint8_t exe_sha256[32];
};
static_assert(sizeof(RngFileHeader)==64,"RNG disk header layout");
inline void store_u64(uint32_t* p,uint64_t value){p[0]=uint32_t(value);p[1]=uint32_t(value>>32);}
// Reproduce CVTTSS2SI from the raw binary32 operand without changing FP state.
inline uint32_t trunc_float_i32(uint32_t bits) {
    unsigned exponent=(bits>>23)&255;uint32_t fraction=bits&0x7fffff;
    if(exponent<127)return 0;
    if(exponent>=159)return 0x80000000u;
    uint64_t magnitude=0x800000u|fraction;int shift=int(exponent)-150;
    if(shift>=0)magnitude<<=shift;else magnitude>>=-shift;
    bool negative=(bits>>31)!=0;
    if(magnitude>(negative?0x80000000ull:0x7fffffffull))return 0x80000000u;
    return negative?uint32_t(0-uint32_t(magnitude)):uint32_t(magnitude);
}
inline bool rng_primitive_bound(const RawValue& v,uint32_t& converted) {
    if(v.type==Undefined||v.type==String)return false;
    if(v.type==Int)converted=v.payload;
    else if(v.type==Bool)converted=v.payload&255;
    else if(v.type==Float)converted=trunc_float_i32(v.payload);
    else converted=0; // Native ToInt default branch; does not invoke object getters.
    return true;
}
}
