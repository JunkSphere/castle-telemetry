#pragma once
#include "captured.hpp"
#include <cmath>
#include <cstdio>
#include <string>

namespace ct {
// Negative inventory counts, unresolved names and unsupported VM types
// are missing. A real zero must survive both the hook and the JSON writer.
inline int32_t health_count(Value v){
    int32_t n=0;
    if((v.type!=Int&&v.type!=Float)||!integer(v,n)||n<0)return -1;
    if(v.type==Float){
        float f;std::memcpy(&f,&v.bits,4);
        if(f!=float(n))return -1;
    }
    return n;
}
inline double health_number(const Captured& v){
    if(v.status==uint8_t(ReadStatus::Ok)){
        if(v.type==Int)return int32_t(v.bits);
        if(v.type==Float){
            float f;std::memcpy(&f,&v.bits,4);
            if(std::isfinite(f))return f;
        }
    }
    return NAN;
}

enum class HealthCause:uint8_t {Unknown,Attack,Food,Animal,Manual,Automatic,Other};
struct PotionCounts {int32_t stock=-1,used=-1;};
struct HealthEvent {
    uint64_t uid=0,source_uid=0,item_uid=0;
    double hp_before=NAN,hp_after=NAN;
    PotionCounts before{},after{};
    int32_t item_type=-1;
    uint32_t observed_uses=0;
    HealthCause cause=HealthCause::Unknown;
    uint8_t slot=0;
    bool present=false,damage=false,observed=false;
};
// A player may spend a potion before calling f_Heal. Scope the initial
// inventory to that specific invocation, never to a previous tick or scene.
struct PotionScope {
    uint64_t uid=0,tick=0;
    PotionCounts start{};
    HealthCause mode=HealthCause::Unknown;
    bool match(HealthEvent& event,uint64_t tick_now){
        if(event.damage||!event.uid||event.uid!=uid||tick!=tick_now||
           (mode!=HealthCause::Manual&&mode!=HealthCause::Automatic))return false;
        uid=0; // The same decrement cannot explain two heals.
        if(start.stock<1||event.before.stock!=start.stock-1)return false;
        if(start.used>=0&&event.before.used>=0&&event.before.used<start.used)return false;
        event.before=start;
        event.cause=mode;
        return true;
    }
};
inline void pickup_health(HealthEvent& event,int32_t item,uint64_t item_uid,bool delivery,uint64_t animal_uid){
    if(item<=0||event.damage)return;
    event.item_type=item;event.item_uid=item_uid;
    if(delivery){
        event.cause=HealthCause::Animal;event.source_uid=animal_uid;
    }else if((item>=2&&item<=7)||(item>=15&&item<=28)){
        event.cause=HealthCause::Food;
    }
}
inline void finish_health(HealthEvent& event,const Captured& hp,PotionCounts counts,uint32_t& uses){
    event.hp_after=health_number(hp);
    event.after=counts;
    if(event.cause==HealthCause::Manual||event.cause==HealthCause::Automatic){
        if(uses<UINT32_MAX)++uses;
    }
    event.observed_uses=uses;event.observed=true;
}
inline const char* health_cause(HealthCause cause){
    switch(cause){
    case HealthCause::Attack:return "attack";
    case HealthCause::Food:return "food";
    case HealthCause::Animal:return "animal_orb";
    case HealthCause::Manual:return "manual_potion";
    case HealthCause::Automatic:return "automatic_potion";
    case HealthCause::Other:return "other_healing";
    default:return "unknown";
    }
}
inline void append_health_event(std::string& json,const HealthEvent& e){
    if(!e.present)return;
    auto id=[](uint64_t n){return n?std::to_string(n):"null";};
    auto count=[](int32_t n){return n>=0?std::to_string(n):"null";};
    auto hp=[](double n)->std::string{
        if(!std::isfinite(n))return "null";
        char buf[40];std::snprintf(buf,sizeof(buf),"%.12g",n);return buf;
    };
    json+=",\"health_event\":{\"kind\":\"";
    json+=e.damage?"damage":"heal";
    json+="\",\"cause\":\"";json+=health_cause(e.cause);
    json+="\",\"slot\":"+id(e.slot)+",\"uid\":"+id(e.uid)+",\"source_uid\":"+id(e.source_uid)
        +",\"item_type\":"+count(e.item_type)+",\"item_uid\":"+id(e.item_uid)
        +",\"hp_before\":"+hp(e.hp_before)+",\"hp_after\":"+hp(e.hp_after)
        +",\"potions_before\":"+count(e.before.stock)+",\"potions_after\":"+count(e.after.stock)
        +",\"potions_used_before\":"+count(e.before.used)+",\"potions_used_after\":"+count(e.after.used)
        +",\"observed_potion_uses\":"+(e.observed?std::to_string(e.observed_uses):"null")+"}";
}
}
