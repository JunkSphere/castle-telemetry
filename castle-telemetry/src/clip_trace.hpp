#pragma once
#include "core.hpp"
#include "json_quote.hpp"
#include <memory>
#include <new>

namespace ct {
constexpr unsigned ClipsPerPage=12,ClipAncestors=12;
enum class ClipSource:uint8_t {Advance,Receiver,Argument,Write};
enum ClipIssue:uint32_t {
    ClipMissing=1,ClipRead=2,ClipLife=4,ClipDetached=8,ClipDepth=16,
    ClipUnpaired=32,ClipName=64,ClipOverflow=128,ClipQueue=256,
    ClipOwner=512,ClipType=1024
};
struct ClipSample {
    Addr object,parent;
    uint32_t cookie;
    int32_t depth;
    uint16_t symbol,frame;
};
struct ClipEvent {
    ClipSample before,vm_scope;
    Addr function;
    uint64_t call,write;
    uint32_t begin,end,parent;
    uint16_t actor_before,actor_after,after,key;
    ClipSource source;
    bool paired;
    char name[64];
};
struct ClipPage {
    ClipEvent rows[ClipsPerPage];
    uint32_t used,total,omitted,first;
};
struct ClipSpan {uint64_t tick=0;unsigned index=0,previous=0;};

// A clip loaded by a different movie can have a different owner from the
// gameplay VM. Pin its link as an identity check only. Never follow it to
// read a stack or resolve an intern key.
inline bool clip_owner(const Memory& m,Addr o,Addr& link,uint32_t& issues){
    uint32_t type=0;
    if(o<0x10000||o>UINT32_MAX-0x108||!m.read(o+0x18,type)){issues|=ClipRead;return false;}
    if(!is_clip(type)){issues|=ClipType;return false;}
    if(!m.read(o+0x104,link)){issues|=ClipRead;return false;}
    // A null link can only identify the actor itself via its slot, UID
    // and cookie. Never use a null link to accept another clip.
    if(!link)return true;
    // Same address bounds as get_context.
    if(link<0x10000||link>UINT32_MAX-0xa800){issues|=ClipOwner;return false;}
    return true;
}
// Raw frame zero is preserved, including on a newly created timeline.
inline bool clip_sample(const Memory& m,Addr owner,Addr o,ClipSample& s,uint32_t& issues){
    Addr link=0;
    if(!clip_owner(m,o,link,issues))return false;
    if(link!=owner){issues|=ClipOwner;return false;}
    s.object=o;
    if(!m.read(o+0xc4,s.parent)||!m.read(o+0xe8,s.cookie)||!m.read(o+0x20,s.depth)
       ||!m.read(o+0xb0,s.symbol)||!m.read(o+0xf2,s.frame)){issues|=ClipRead;return false;}
    return true;
}
inline bool clip_belongs(const Memory& m,Addr owner,Addr root,Addr actor,Addr o,uint32_t& issues){
    for(unsigned i=0;i<=ClipAncestors;i++){
        if(!o||o==root)return false;
        if(o==actor)return true;
        if(!owner)return false;
        uint32_t type=0,link=0;
        if(o<0x10000||o>UINT32_MAX-0x108||!m.read(o+0x18,type)){issues|=ClipRead;return false;}
        if(!is_clip(type))return false;
        if(!m.read(o+0x104,link)||!m.read(o+0xc4,o)){issues|=ClipRead;return false;}
        if(link!=owner)return false;
    }
    issues|=ClipDepth;
    return false;
}
// A VM stack sample is evidence of the active scope at the boundary,
// independent of the receiver. It cannot establish callback entry or exit.
inline void clip_vm_sample(const Memory& m,Addr vm,Addr root,Addr actor,Addr owner,ClipEvent& row){
    if(vm<0x10000||vm>UINT32_MAX-0x2ea8)return;
    uint32_t depth=0,type=0,ignored=0;
    Addr o=0;
    if(m.read(vm+0x2ea4,depth)&&depth<32&&m.read(vm+0x2e24+4*depth,o)&&
       o>=0x10000&&o<=UINT32_MAX-0x1c&&m.read(o+0x18,type)&&type==0x200)row.function=o;
    ClipSample s{};
    if(m.read(vm+0x2718,depth)&&depth<64&&m.read(vm+0x2618+4*depth,o)&&
       clip_belongs(m,owner,root,actor,o,ignored)&&clip_sample(m,owner,o,s,ignored))row.vm_scope=s;
}
struct ClipTrace {
    // Spans contain indices, so a nested dispatch can move the buffer
    // without invalidating its caller. Retain capacity between ticks.
    std::unique_ptr<ClipEvent[]> rows;
    uint32_t capacity=0;
    using Allocate=ClipEvent* (*)(uint32_t) noexcept;
    Allocate allocate=[](uint32_t n) noexcept {return new(std::nothrow) ClipEvent[n];};
    uint64_t tick=0,uid=0;
    Addr actor=0,owner=0;
    uint32_t cookie=0,issues=0,order=0,used=0,omitted=0,top=0;
    bool grow() noexcept {
        // Reserve space for two 32-bit boundaries per observation, even
        // for spans that have not yet returned. Check byte size on x86.
        constexpr size_t by_size=PTRDIFF_MAX/sizeof(ClipEvent);
        constexpr uint32_t max_rows=by_size<UINT32_MAX/2?uint32_t(by_size):UINT32_MAX/2;
        if(capacity>=max_rows)return false;
        const uint32_t next=capacity==0?64:(capacity>max_rows/2?max_rows:capacity*2);
        auto* data=allocate(next);
        if(!data)return false;
        if(used)std::memcpy(data,rows.get(),sizeof(ClipEvent)*used);
        rows.reset(data);
        capacity=next;
        return true;
    }
    void begin(uint64_t t){
        tick=t;actor=owner=cookie=0;uid=0;issues=ClipMissing;
        order=used=omitted=top=0;
    }
    void select(const Memory& m,Addr object,const Identity* id){
        if(!id||id->object!=object||!id->actor_tick||id->actor_tick+1!=tick||!id->uid)return;
        Addr link=0;
        ClipSample s{};
        if(!clip_owner(m,object,link,issues)||!clip_sample(m,link,object,s,issues))return;
        if(s.cookie!=id->cookie){issues|=ClipLife;return;}
        actor=object;owner=link;cookie=id->cookie;uid=id->uid;
        issues=link?0u:uint32_t(ClipOwner);
    }
    bool live(uint64_t id,const ClipSample& a){
        if(actor&&a.object==actor&&id==uid&&a.cookie==cookie)return true;
        issues|=ClipLife;actor=0;return false;
    }
    ClipSpan open(ClipSource source,const ClipSample& s,uint16_t actor_frame,
                  uint16_t key,uint64_t call,uint64_t write=0){
        // Keep a consistent prefix on allocation failure. Do not retry
        // inside the failed span or discard its already-open parents.
        if(omitted||(used==capacity&&!grow())){
            if(omitted!=UINT32_MAX)++omitted;
            issues|=ClipOverflow;
            return {};
        }
        ClipSpan span{tick,++used,top};
        auto& row=rows[used-1];row={};
        row.source=source;row.before=s;row.actor_before=actor_frame;
        row.key=key;row.call=call;row.write=write;row.begin=++order;
        row.parent=top?rows[top-1].begin:0;
        top=used;
        return span;
    }
    void close(ClipSpan span,const ClipSample* s,uint16_t actor_frame){
        if(!span.index||span.tick!=tick)return;
        if(span.index!=top){issues|=ClipUnpaired;return;}
        auto& row=rows[top-1];top=span.previous;
        row.end=row.write?row.begin:++order;
        const auto& b=row.before;
        if(!s||b.object!=s->object||b.cookie!=s->cookie||b.parent!=s->parent||
           b.symbol!=s->symbol||b.depth!=s->depth){issues|=ClipDetached;return;}
        row.paired=true;row.after=s->frame;row.actor_after=actor_frame;
    }
    void page(ClipPage& out,unsigned first)const{
        out.first=first;out.total=used;out.omitted=omitted;
        out.used=used-first<ClipsPerPage?used-first:ClipsPerPage;
        for(unsigned i=0;i<out.used;i++)out.rows[i]=rows[first+i];
    }
};
inline void append_clip_trace(std::string& r,uint64_t uid,const ClipPage& page){
    static const char* kinds[]={"advance","receiver","argument0","write"};
    auto n=[](auto v){return std::to_string(v);};
    r+=",\"uid\":"+n(uid)+",\"coverage\":\"partial\",\"first\":"+n(page.first)
        +",\"total\":"+n(page.total)+",\"trace_omitted\":"+n(page.omitted)+",\"clips\":[";
    for(unsigned i=0;i<page.used;i++){
        const auto& x=page.rows[i];const auto& b=x.before;
        if(i)r+=',';
        r+="{\"source\":"+quoted(kinds[unsigned(x.source)])+",\"begin\":"+n(x.begin)
            +",\"end\":"+n(x.end)+",\"scope\":"+n(x.parent)+",\"clip\":"+n(b.object)
            +",\"cookie\":"+n(b.cookie)+",\"parent\":"+n(b.parent)+",\"depth\":"+n(b.depth)
            +",\"symbol\":"+n(b.symbol)+",\"frame\":"+n(b.frame)+",\"actor_frame\":"+n(x.actor_before)
            +",\"after\":"+(x.paired?n(x.after):"null")+",\"actor_after\":"+(x.paired?n(x.actor_after):"null");
        if(x.function)r+=",\"vm_function\":"+n(x.function);
        const auto& scope=x.vm_scope;
        if(scope.object)r+=",\"vm_scope\":{\"clip\":"+n(scope.object)+",\"cookie\":"+n(scope.cookie)
            +",\"frame\":"+n(scope.frame)+",\"symbol\":"+n(scope.symbol)+",\"depth\":"+n(scope.depth)
            +",\"parent\":"+n(scope.parent)+"}";
        if(x.key)r+=",\"key\":"+n(x.key);
        if(*x.name)r+=",\"method\":"+quoted(x.name);
        if(x.call)r+=",\"call\":"+n(x.call);
        if(x.write)r+=",\"write_order\":"+n(x.write);
        r+='}';
    }
    r+=']';
}
}
