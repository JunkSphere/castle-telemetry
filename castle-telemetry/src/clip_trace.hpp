#pragma once
#include "core.hpp"
#include "json_quote.hpp"

namespace ct {
constexpr unsigned ClipLimit=128,ClipsPerPage=12,ClipAncestors=12;
enum class ClipSource:uint8_t {Advance,Receiver,Argument,Write};
enum ClipIssue:uint32_t {
    ClipMissing=1,ClipRead=2,ClipLife=4,ClipDetached=8,ClipDepth=16,
    ClipUnpaired=32,ClipName=64,ClipOverflow=128,ClipQueue=256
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

// A parent link alone is insufficient: stale nodes can point into another VM.
// Raw frame zero is preserved, including on a newly created timeline.
inline bool clip_sample(const Memory& m,Addr vm,Addr o,ClipSample& s){
    uint32_t type=0,link=0;
    s.object=o;
    return vm&&o>=0x10000&&o<=UINT32_MAX-0x108&&m.read(o+0x18,type)&&is_clip(type)
        &&m.read(o+0x104,link)&&link==vm&&m.read(o+0xc4,s.parent)
        &&m.read(o+0xe8,s.cookie)&&m.read(o+0x20,s.depth)
        &&m.read(o+0xb0,s.symbol)&&m.read(o+0xf2,s.frame);
}
inline bool clip_belongs(const Memory& m,Addr vm,Addr root,Addr actor,Addr o,uint32_t& issues){
    for(unsigned i=0;i<=ClipAncestors;i++){
        if(!o||o==root)return false;
        if(o==actor)return true;
        uint32_t type=0,link=0;
        if(o<0x10000||o>UINT32_MAX-0x108||!m.read(o+0x18,type)){issues|=ClipRead;return false;}
        if(!is_clip(type))return false;
        if(!m.read(o+0x104,link)||!m.read(o+0xc4,o)){issues|=ClipRead;return false;}
        if(link!=vm)return false;
    }
    issues|=ClipDepth;
    return false;
}
// A VM stack sample is evidence of the active scope at the boundary,
// independent of the receiver. It cannot establish callback entry or exit.
inline void clip_vm_sample(const Memory& m,Addr vm,Addr root,Addr actor,ClipEvent& row){
    if(!vm||vm>UINT32_MAX-0x2ea8)return;
    uint32_t depth=0,type=0,ignored=0;
    Addr o=0;
    if(m.read(vm+0x2ea4,depth)&&depth<32&&m.read(vm+0x2e24+4*depth,o)&&
       o>=0x10000&&o<=UINT32_MAX-0x1c&&m.read(o+0x18,type)&&type==0x200)row.function=o;
    ClipSample s{};
    if(m.read(vm+0x2718,depth)&&depth<64&&m.read(vm+0x2618+4*depth,o)&&
       clip_belongs(m,vm,root,actor,o,ignored)&&clip_sample(m,vm,o,s))row.vm_scope=s;
}
struct ClipTrace {
    ClipEvent rows[ClipLimit]{};
    uint64_t tick=0,uid=0;
    Addr actor=0;
    uint32_t cookie=0,issues=0,order=0,used=0,omitted=0,top=0;
    void begin(uint64_t t,Addr object,uint32_t life,uint64_t id){
        tick=t;actor=object;cookie=life;uid=id;
        issues=actor&&uid?0u:uint32_t(ClipMissing);
        order=used=omitted=top=0;
    }
    bool live(uint64_t id,const ClipSample& a){
        if(actor&&a.object==actor&&id==uid&&a.cookie==cookie)return true;
        issues|=ClipLife;actor=0;return false;
    }
    ClipSpan open(ClipSource source,const ClipSample& s,uint16_t actor_frame,
                  uint16_t key,uint64_t call,uint64_t write=0){
        if(used==ClipLimit){++omitted;issues|=ClipOverflow;return {};}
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
