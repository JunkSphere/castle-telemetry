#pragma once
#include "core.hpp"
#include <string>

namespace ct {
// Only the four readings and slot flags cross the recorder queue. Do not collect addresses,
// account identifiers, names or packets for this measurement.
struct PlayerPing {
    uint32_t ms[4]{};
    unsigned known=0,local=0,present=0;
};

// The worker has already verified the executable and runtime profile. Mirror
// IsNetGame and GetPlayerPing using safe copies on the snapshot thread. The
// script need not query ping on this tick. Never call the network provider.
inline PlayerPing player_ping(const Memory& memory, Addr base) {
    auto field=[&](Addr p, unsigned offset, auto& out) {
        return p>=0x10000 && offset<=UINT32_MAX-p && memory.read(p+offset,out);
    };
    if(base<0x10000 || base>UINT32_MAX-0x391284)return {};
    auto typed=[&](Addr object,unsigned table) {
        Addr v=0;
        return memory.read(object,v) && v==base+table;
    };
    Addr manager=0,net=0,session=0;
    uint32_t mode=0;
    uint8_t online=0,count=0;
    if(!field(base,0x391284,manager) || !field(manager,0x18,mode) || !mode ||
       !field(manager,0x771,online) || !online || !field(manager,0xc,net) ||
       !typed(net,0x1cbc54) || !field(net,0xc,session) || !typed(session,0x1cbef8) ||
       !field(session,0x11c,count) || count==0 || count>4)return {};

    PlayerPing result;
    unsigned seen=0;
    for(unsigned i=0;i<count;++i){
        const unsigned offset=0x2c+i*4;
        Addr player=0,peer=0,check=0;
        uint8_t slot=0,flags=0,ready=0;
        uint32_t ms=0;
        // The session list can be out of order. Split-screen players on
        // one remote machine may have distinct slots but share a peer.
        if(!field(session,offset,player) || !typed(player,0x1cbd50) ||
           !field(player,0x58,slot) || slot<1 || slot>4)continue;
        const unsigned bit=1u<<(slot-1);
        if(seen&bit){
            result.known&=~bit;
            result.present&=~bit;
            result.local&=~bit;
            continue;
        }
        seen|=bit;
        if(!field(player,0x5a,flags) || !field(player,0x4c,peer))continue;
        const bool local=(flags&4)!=0;
        // GetPlayerPing returns zero for a null peer. Only expose that
        // convention on a confirmed local slot, never a missing remote.
        bool measured=local && !peer;
        if(peer && (local || (field(peer,0x98,ready) && (ready&0x10))))
            measured=field(peer,0x18,ms) && ms<0x7fffffff;
        // Reject a peer or slot recycled during the observation.
        uint8_t again=0;
        if(!field(player,0x4c,check) || check!=peer ||
           !field(player,0x58,again) || again!=slot ||
           !field(player,0x5a,again) || ((again^flags)&4) ||
           !field(session,offset,check) || check!=player)continue;
        result.known|=bit;
        if(local)result.local|=bit;
        if(measured && (local || (field(peer,0x98,again) && (again&0x10)))){
            result.ms[slot-1]=ms;
            result.present|=bit;
        }
    }
    if(!result.known)return {};
    Addr current=0;
    uint8_t size=0;
    if(!field(session,0x11c,size) || size!=count ||
       !field(net,0xc,current) || current!=session ||
       !field(manager,0xc,current) || current!=net ||
       !field(manager,0x771,online) || !online ||
       !field(manager,0x18,mode) || !mode ||
       !field(base,0x391284,current) || current!=manager)return {};
    return result;
}

inline void append_player_ping(std::string& json,const PlayerPing& ping) {
    if(!ping.known)return;
    json+=",\"ping_ms\":[";
    for(unsigned i=0;i<4;++i){
        if(i)json+=',';
        if(ping.present&(1u<<i))json+=std::to_string(ping.ms[i]);
        else json+="null";
    }
    json+="],\"ping_local\":[";
    for(unsigned i=0;i<4;++i){
        if(i)json+=',';
        if(!(ping.known&(1u<<i)))json+="null";
        else json+=(ping.local&(1u<<i))?"true":"false";
    }
    json+=']';
}
}
