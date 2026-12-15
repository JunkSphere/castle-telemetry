#pragma once
#include "core.hpp"
namespace ct {
// MAIN.f_FirstTimeInitPlayers creates hud1..hud4. Ports can go up to
// eight, and are never interchangeable with one-based player slots.
constexpr unsigned HumanSlots=4;
struct PlayerKeys {
    uint16_t hud[HumanSlots]{},overlay[HumanSlots]{},tag=0,player=0,port=0;
    uint16_t stats=0,stuff=0,select=0,local_get=0,player_get=0;
};
struct HudIdentity {
    unsigned port=0;
    bool active=false,valid=false;
    Addr hud=0;
};
template<class Get> HudIdentity read_hud(unsigned slot,Addr hud,const PlayerKeys& keys,uint16_t active,Get get){
    if(!hud||!slot||slot>HumanSlots)return {};
    int32_t number=0,port=0,on=0;
    // Do not attach retained text from a disconnected or recycled slot.
    if(!integer(get(hud,keys.player),number)||number!=int32_t(slot))return {};
    if(!integer(get(hud,active),on))return {};
    if(!integer(get(hud,keys.port),port)||port<1||port>8)port=0;
    return {unsigned(port),on!=0,true,hud};
}
template<class Lookup> unsigned slot_for_port(unsigned port,Lookup lookup){
    unsigned slot=0;
    if(!port||port>8)return 0;
    for(unsigned i=1;i<=HumanSlots;i++){
        const auto h=lookup(i);
        if(h.valid&&h.active&&h.port==port){
            if(slot)return 0;
            slot=i;
        }
    }
    return slot;
}
inline bool usable_player_text(const char* text,bool field){
    if(!text||!*text)return false;
    if(!field)return true; // an actual returned player name can be any string
    if(!std::strcmp(text,"Gamertag")||!std::strcmp(text,"MMMMMMMMMMMMMMM"))return false;
    for(auto p=text;*p;p++)if(static_cast<unsigned char>(*p)>32)return true;
    return false;
}
}
