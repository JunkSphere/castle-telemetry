#pragma once
#include "camera.hpp"
#include <cstdio>
#include <string>

namespace ct {
constexpr unsigned ProjectileContactLimit=16;
enum class ContactEvidence:uint8_t {Unknown,Victim,Blocked,Block1,Stun,DamageCall};
struct ContactPosition {
    double x=NAN,y=NAN,body_y=NAN,h=NAN;
};
struct ProjectileContact {
    uint64_t projectile_uid=0,target_uid=0;
    ContactPosition projectile,target;
    double target_w=NAN,zone_x=NAN;
    unsigned ordinal=0,omitted=0;
    ContactEvidence evidence=ContactEvidence::Unknown;
};

// One slot per method depth. Only the final victim of a successful check
// can reach its immediate sibling hit_function. Keep VM addresses out of
// ProjectileContact, which is the only part copied to the writer.
enum class ContactPhase:uint8_t {Idle,Checking,Waiting,Handling};
struct ProjectileCheck {
    ContactPhase phase=ContactPhase::Idle;
    uint64_t call=0,tick=0,stamp=0;
    Addr shot=0,target=0;
    uint32_t cookie=0;
    unsigned pool=0;
    bool cleared=false;
    ProjectileContact row;
};
inline void append_projectile_contact(std::string& json,uint64_t parent,const ProjectileContact& r){
    auto number=[](double n)->std::string{
        if(!std::isfinite(n))return "null";
        char buf[40];std::snprintf(buf,sizeof(buf),"%.17g",n);return buf;
    };
    const char* result="unknown";
    const char* source="none";
    switch(r.evidence){
    case ContactEvidence::Victim:result="contact";source="victim";break;
    case ContactEvidence::Blocked:result="blocked";source="gotoAndStop:blocked";break;
    case ContactEvidence::Block1:result="blocked";source="gotoAndStop:block1";break;
    case ContactEvidence::Stun:result="stun";source="victim+gotoAndStop:stun";break;
    case ContactEvidence::DamageCall:result="damage_call";source="victim+f_Damage";break;
    default:break;
    }
    json+=",\"parent_call_id\":"+std::to_string(parent)+",\"ordinal\":"+std::to_string(r.ordinal);
    json+=",\"projectile_uid\":"+(r.projectile_uid?std::to_string(r.projectile_uid):"null");
    json+=",\"target_uid\":"+(r.target_uid?std::to_string(r.target_uid):"null");
    json+=",\"projectile_x\":"+number(r.projectile.x)+",\"projectile_y\":"+number(r.projectile.y)
        +",\"projectile_body_y\":"+number(r.projectile.body_y)+",\"projectile_h\":"+number(r.projectile.h)
        +",\"target_x\":"+number(r.target.x)+",\"target_y\":"+number(r.target.y)
        +",\"target_body_y\":"+number(r.target.body_y)+",\"target_h\":"+number(r.target.h)
        +",\"target_w\":"+number(r.target_w)+",\"target_zone_x\":"+number(r.zone_x);
    json+=",\"result\":\"";json+=result;json+="\",\"evidence\":\"";json+=source;json+="\"";
    if(r.omitted)json+=",\"trace_omitted\":"+std::to_string(r.omitted);
}
}
