#pragma once
#include "core.hpp"
#include <cmath>
#include <string>
#include <cstdio>
namespace ct {
// Grouped by receiver. Values belong to the particular invocation, before
// its first instruction. No property getters or script callbacks are run.
inline constexpr const char* HitFields[]={
    "punch_group","punch_num","hitnohit","stomping","splashattack","unblockable",
    "invincible_timer","body_y","owner","victim",
    "alive","jumping","nohit","onground","body_y","invincible_timer","toss_clock",
    "blocking","frozen","uniquehit","health","fire_timer","air_block_odds","full_block_odds","blocks","human"
};
constexpr unsigned HitCount=sizeof(HitFields)/sizeof(*HitFields), TargetStart=10;
static_assert(HitCount<=32);
struct HitState {
    uint32_t known=0,absent=0;
    float value[HitCount]{};
    bool present=false;
};
inline void hit_field(HitState& out,unsigned i,Value v,Addr target){
    if(i>=HitCount)return;
    const uint32_t bit=1u<<i;
    if(v.status==ReadStatus::Missing||(v.status==ReadStatus::Ok&&v.type==Undefined)){
        out.absent|=bit;return;
    }
    if(v.status!=ReadStatus::Ok)return;
    float f;
    if(i==8||i==9){
        if(!target||!is_object(v.type))return;
        f=v.object==target?1.f:0.f;
    }else if(v.type==Float)std::memcpy(&f,&v.bits,sizeof(f));
    else if(v.type==Int)f=float(int32_t(v.bits));
    else if(v.type==Bool)f=(v.bits&255)?1.f:0.f;
    else return;
    if(!std::isfinite(f))return;
    out.known|=bit;out.value[i]=f;
}
inline std::string hit_json(const HitState& h){
    std::string out="{\"attacker\":{";
    for(unsigned i=0;i<HitCount;++i){
        if(i==TargetStart)out+="},\"target\":{";
        else if(i)out+=',';
        out+="\"";out+=i==8?"owner_is_target":i==9?"victim_is_target":HitFields[i];out+="\":";
        if(h.known&(1u<<i)){char str[32]{};std::snprintf(str,sizeof(str),"%.9g",double(h.value[i]));out+=str;}
        else out+="null";
    }
    return out+"},\"absent\":"+std::to_string(h.absent)+"}";
}
}
