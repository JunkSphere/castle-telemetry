#pragma once
#include "identity_cache.hpp"
#include "json_quote.hpp"

namespace ct {
constexpr unsigned RngArgLimit=8;
// Additional JSON evidence only. No fields in the binary RNG records change.
struct RngSite {
    char function[64]{};
    uint64_t uid=0,code_hash=0;
    uint16_t offset=UINT16_MAX;
    bool global=false,have_code=false,unique=false;
    uint64_t actor_args[RngArgLimit]{};
};

// script_state is embedded at +0x108 in the profiled MovieClip/Scene.
// Require both context links to agree. Never borrow an enclosing dispatch's
// receiver, an actor passed as an argument, or the most recent entity.
inline Addr rng_receiver(const Memory& m,Addr vm,Addr state) {
    if(!vm||state<0x10108||state>UINT32_MAX-0x40)return 0;
    const Addr receiver=state-0x108;
    Addr owner=0,link=0;
    uint32_t type=0;
    if(!m.read(state,owner)||owner!=vm||!m.read(receiver+0x104,link)||link!=vm||
       !m.read(receiver+0x18,type)||!is_clip(type))return 0;
    return receiver;
}
inline uint64_t rng_actor_uid(const Memory& m,Addr actor,const Identity* life,uint64_t tick,uint16_t active) {
    if(!life||life->object!=actor||!life->uid||
       !life->active_known||!life->active||!life->actor_tick||
       tick<life->actor_tick||tick-life->actor_tick>1)return 0;
    uint32_t cookie=0;
    if(!m.read(actor+0xe8,cookie)||life->cookie!=cookie)return 0;
    Addr cell=0;int32_t now=0;
    if(table_find(m,actor+4,active,cell)==ReadStatus::Ok&&
       integer(cell_value(m,cell),now)&&now)return life->uid;
    return 0;
}
inline void rng_attribute(RngSite& site,const Memory& m,Addr receiver,Addr root,
                          uint32_t root_cookie,const Identity* life,uint64_t tick,uint16_t active) {
    if(!receiver)return;
    if(receiver==root){
        uint32_t cookie=0,type=0;
        site.global=m.read(receiver+0xe8,cookie)&&cookie==root_cookie&&m.read(receiver+0x18,type)&&type==Scene;
        return;
    }
    site.uid=rng_actor_uid(m,receiver,life,tick,active);
}

// Only on the simulation thread. Save each identity before the VM binds
// the arguments and can reuse their temporaries. Never queue the pointers.
struct RngInvocation {
    uint64_t tick,uid[RngArgLimit];
    Addr actor[RngArgLimit];
    uint32_t caller_depth;
};
inline void rng_snapshot_args(RngInvocation& call,const Memory& m,const IdentityCache& actors,
                              Addr vm,uint64_t tick,uint16_t active,Addr args,unsigned count) {
    call={};
    if(!tick||!active||!args)return;
    for(unsigned i=0;i<count&&i<RngArgLimit;++i){
        Addr ptr=0;RawValue arg{};
        if(args>UINT32_MAX-i*4||!m.read(args+i*4,ptr)||!m.read(ptr,arg)||
           arg.type!=Clip||!arg.object||arg.object>UINT32_MAX-0x148)continue;
        const auto uid=rng_actor_uid(m,arg.object,actors.find(arg.object),tick,active);
        if(!uid||rng_receiver(m,vm,arg.object+0x108)!=arg.object)continue;
        call.actor[i]=arg.object;
        call.uid[i]=uid;
        call.tick=tick;
    }
    if(call.tick&&(!m.read(vm+0x2ea4,call.caller_depth)||call.caller_depth>=31))call.tick=0;
}
inline void rng_attach_args(RngSite& site,const RngInvocation& call,const Memory& m,
                            const IdentityCache& actors,Addr vm,uint64_t tick,uint16_t active) {
    // The top named dispatch must match the receiver and function. Check
    // VM depth too, so an unobserved recursive call cannot inherit its args.
    uint32_t depth=0;
    if(!call.tick||call.tick!=tick||!m.read(vm+0x2ea4,depth)||depth!=call.caller_depth+1)return;
    for(unsigned i=0;i<RngArgLimit;++i){
        const Addr actor=call.actor[i];
        if(call.uid[i]&&rng_receiver(m,vm,actor+0x108)==actor&&
           rng_actor_uid(m,actor,actors.find(actor),tick,active)==call.uid[i])
            site.actor_args[i]=call.uid[i];
    }
}

// Inspect only the current function, using the length and code pointer
// documented in RESEARCH.md. The profiled dispatcher passes &local[-0x10]
// as opcode data, with the script state at -4. Treat the three words as
// opaque. Accept a cursor only when a *single* decoded ActionRandom starts
// or ends at that address. An immediate byte equal to 0x30 is not an opcode.
inline void rng_location(RngSite& site,const Memory& m,Addr function,Addr opcode,bool named_dispatch) {
    uint16_t size=0;Addr code=0;uint32_t type=0;
    if(!function||function>UINT32_MAX-0x30||!m.read(function+0x18,type)||type!=0x200||
       !m.read(function+0x22,size)||!size||!m.read(function+0x2c,code)||
       code<0x10000||code>UINT32_MAX-size)return;
    Addr cursors[3]{};
    const bool have_cursors=m.read(opcode,cursors);
    uint64_t hash=14695981039346656037ull;
    unsigned count=0,matches=0,only=0,found=0,skip=0,header=0,low=0;
    bool valid=true;
    // The u16 length bounds total work. Chunk the copy to keep the hook's
    // stack small even for large functions and never retain a code pointer.
    uint8_t block[256];
    for(unsigned pos=0;pos<size;){
        const unsigned take=size-pos<sizeof(block)?size-pos:sizeof(block);
        if(!m.copy(m.user,code+pos,block,take))return;
        for(unsigned i=0;i<take;++i,++pos){
            const auto b=block[i];
            hash=(hash^b)*1099511628211ull;
            if(!valid)continue;
            if(skip){--skip;continue;}
            if(header){
                if(header==2)low=b;
                else skip=low+(unsigned(b)<<8);
                --header;continue;
            }
            // Function, With and Try have out-of-line bodies. Decline
            // offsets for those bodies or malformed data rather than
            // mistaking nested instructions for the caller's actions.
            if((!b&&pos+1!=size)||b==0x8e||b==0x9b||b==0x94||b==0x8f){valid=false;continue;}
            if(b>=0x80){header=2;continue;}
            if(b!=0x30)continue;
            ++count;only=pos;
            if(have_cursors)for(Addr cursor:cursors)
                if(cursor==code+pos||cursor==code+pos+1){++matches;found=pos;break;}
        }
    }
    site.code_hash=hash;site.have_code=true;
    if(!valid||header||skip)return;
    if(count==1&&named_dispatch){site.offset=uint16_t(only);site.unique=true;}
    else if(matches==1)site.offset=uint16_t(found);
}
inline std::string rng_site_fields(uint64_t id,const RngSite& site) {
    char digest[17];
    std::snprintf(digest,sizeof(digest),"%016llx",static_cast<unsigned long long>(site.code_hash));
    std::string json=",\"rng_call_id\":"+std::to_string(id);
    json+=",\"function\":"+(site.function[0]?quoted(site.function):"null");
    json+=",\"code_hash\":"+(site.have_code?quoted(digest):"null");
    json+=",\"offset\":"+(site.offset!=UINT16_MAX?std::to_string(site.offset):"null");
    json+=",\"offset_source\":";
    json+=site.offset==UINT16_MAX?"null":site.unique?"\"only_random\"":"\"cursor_candidate\"";
    json+=",\"attribution\":";
    json+=site.uid?"\"actor\"":site.global?"\"global\"":"\"unknown\"";
    json+=",\"uid\":"+(site.uid?std::to_string(site.uid):"null");
    bool any=false;
    for(unsigned i=0;i<RngArgLimit;++i)if(site.actor_args[i]){
        json+=any?",":",\"actor_args\":[";
        json+="{\"index\":"+std::to_string(i)+",\"uid\":"+std::to_string(site.actor_args[i])+"}";
        any=true;
    }
    if(any)json+=']';
    return json;
}
}
