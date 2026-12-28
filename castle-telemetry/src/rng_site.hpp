#pragma once
#include "identity_cache.hpp"
#include "json_quote.hpp"

namespace ct {
constexpr unsigned RngArgLimit=8;
enum class ArgStatus:uint8_t {
    None,Verified,Partial,NoArgs,NoActor,SnapshotRejected,SnapshotMissing,
    DispatchMismatch,DepthMismatch,ActorChanged
};
enum class ArgProof:uint8_t {None,Frame,Depth};
// Additional JSON evidence only. No fields in the binary RNG records change.
struct RngSite {
    char function[64]{};
    uint64_t uid=0,code_hash=0;
    uint16_t offset=UINT16_MAX;
    bool global=false,have_code=false,unique=false;
    uint64_t actor_args[RngArgLimit]{};
    ArgStatus arg_status=ArgStatus::None;
    ArgProof arg_proof=ArgProof::None;
    uint8_t candidates=0,snapshots=0;
    uint16_t argc=0;
    uint32_t entry_depth=UINT32_MAX,site_depth=UINT32_MAX;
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
    uint8_t candidates,snapshots;
};
// An argument can be a clip from another loaded movie. It need not own
// the receiver's script state. Require the actor already tracked by this
// gameplay context, an actual clip and the same live allocation instead.
inline uint64_t rng_argument_uid(const Memory& m,const IdentityCache& actors,Addr o,
                                 uint64_t tick,uint16_t active) {
    if(o<0x10000||o>UINT32_MAX-0x140)return 0;
    const auto* life=actors.find(o);
    uint32_t type=0;
    if(!life||!m.read(o+0x18,type)||!is_clip(type))return 0;
    return rng_actor_uid(m,o,life,tick,active);
}
inline void rng_snapshot_args(RngInvocation& call,const Memory& m,const IdentityCache& actors,
                              Addr vm,uint64_t tick,uint16_t active,Addr args,unsigned count) {
    call={};
    if(!tick||!args)return;
    call.caller_depth=UINT32_MAX;
    for(unsigned i=0;i<count&&i<RngArgLimit;++i){
        Addr ptr=0;RawValue arg{};
        if(args>UINT32_MAX-i*4||!m.read(args+i*4,ptr)||!ptr||!m.read(ptr,arg))continue;
        // A snapshot exists only once at least one argument was readable.
        call.tick=tick;
        if((!is_clip(arg.type)&&arg.type!=Object)||!arg.object)continue;
        call.candidates|=uint8_t(1u<<i);
        const auto uid=rng_argument_uid(m,actors,arg.object,tick,active);
        if(!uid)continue;
        call.actor[i]=arg.object;
        call.uid[i]=uid;
        call.snapshots|=uint8_t(1u<<i);
    }
    if(call.snapshots&&!m.read(vm+0x2ea4,call.caller_depth))call.caller_depth=UINT32_MAX;
}

// In the profiled interpreter the opcode data pointer is EBP-0x10.
// Compare its saved script state and the dispatch's original argument
// vector address, not the contents of temporaries the VM may have reused.
inline bool rng_dispatch_frame(const Memory& m,Addr opcode,Addr state,uint16_t name,
                               uint16_t count,Addr args) {
    if(!state||!name||!count||!args||opcode<0x10000||opcode>UINT32_MAX-36)return false;
    uint32_t saved=0,params[3]{};
    return m.read(opcode+12,saved)&&saved==state&&m.read(opcode+24,params)&&
           uint16_t(params[0])==name&&params[1]==count&&params[2]==args;
}

inline void rng_attach_args(RngSite& site,const RngInvocation& call,const Memory& m,
                            const IdentityCache& actors,Addr vm,uint64_t tick,uint16_t active,
                            bool frame_match=false) {
    // Caller already matched the top dispatch's receiver and active function.
    if(!call.tick||call.tick!=tick){site.arg_status=ArgStatus::SnapshotMissing;return;}
    site.candidates=call.candidates;
    site.snapshots=call.snapshots;
    if(!call.snapshots){
        site.arg_status=call.candidates?ArgStatus::SnapshotRejected:ArgStatus::NoActor;
        return;
    }
    site.entry_depth=call.caller_depth;
    if(!m.read(vm+0x2ea4,site.site_depth))site.site_depth=UINT32_MAX;
    if(frame_match)site.arg_proof=ArgProof::Frame;
    else if(call.caller_depth<31&&site.site_depth==call.caller_depth+1)site.arg_proof=ArgProof::Depth;
    else {site.arg_status=ArgStatus::DepthMismatch;return;}
    uint8_t verified=0;
    for(unsigned i=0;i<RngArgLimit;++i){
        if(call.uid[i]&&rng_argument_uid(m,actors,call.actor[i],tick,active)==call.uid[i]){
            site.actor_args[i]=call.uid[i];
            verified|=uint8_t(1u<<i);
        }
    }
    site.arg_status=!verified?ArgStatus::ActorChanged:
        verified==call.snapshots?ArgStatus::Verified:ArgStatus::Partial;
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
    if(site.arg_status!=ArgStatus::None){
        static constexpr const char* names[]={"none","verified","partial","no_args","no_actor",
            "snapshot_rejected","snapshot_missing","dispatch_mismatch","depth_mismatch","actor_changed"};
        json+=",\"actor_arg_status\":\"";json+=names[unsigned(site.arg_status)];json+='"';
        if(site.arg_status!=ArgStatus::DispatchMismatch){
            json+=",\"actor_arg_count\":"+std::to_string(site.argc);
            json+=",\"actor_arg_candidates\":"+std::to_string(site.candidates);
            json+=",\"actor_arg_snapshots\":"+std::to_string(site.snapshots);
        }
        if(site.arg_proof!=ArgProof::None)
            json+=site.arg_proof==ArgProof::Frame?",\"actor_arg_proof\":\"frame\"":",\"actor_arg_proof\":\"depth\"";
        if(site.arg_status==ArgStatus::DepthMismatch){
            const auto depth=[](unsigned d){return d<32?std::to_string(d):"null";};
            json+=",\"actor_arg_entry_depth\":"+depth(site.entry_depth);
            json+=",\"actor_arg_site_depth\":"+depth(site.site_depth);
        }
    }
    return json;
}
}
