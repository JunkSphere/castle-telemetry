#pragma once
#include "core.hpp"

// No heap allocation, game getter or string formatting in the scanner.
// Parent ordinals refer only to this snapshot. The writer owns path construction.
namespace ct {
constexpr unsigned AttrLimit=4096, AttrPerPage=70, AttrTextSize=1664;
enum AttrSource:uint8_t { Own=0, Child, Instance, Element, Length };
enum AttrIssue:uint32_t {
    AttributeRead=1, AttributeCap=2, AttributeName=4, AttributeTime=8,
    AttributeQueue=16, AttributeNoIdentity=32, AttributeProtocol=64, AttributeString=128
};
struct AttrConfig {
    bool enabled=true, children=false, stat_arrays=true;
    unsigned depth=0, limit=AttrLimit, budget_us=2500;
    bool resistances=false;
    bool collect() const {return enabled||resistances;}
};
struct AttrItem {
    uint16_t name,parent;
    uint8_t source,status,depth,reserved;
    uint32_t type,bits,object,cookie;
};
static_assert(sizeof(AttrItem)==24,"compact snapshots");
struct AttrScratch { AttrItem items[AttrLimit]; };
struct AttributeScanner {
    const Memory& memory;
    AttrScratch& buf;
    const AttrConfig& cfg;
    void* user;
    bool (*expired)(void*);
    unsigned count=0,issues=0;
    uint16_t stats[3]{};
    bool room() {
        if(count>=cfg.limit||count>=AttrLimit){issues|=AttributeCap;return false;}
        if((count&31)==0 && expired && expired(user)){issues|=AttributeTime;return false;}
        return true;
    }
    void put(unsigned parent,uint16_t key,AttrSource source,Value v) {
        auto& out=buf.items[count++];
        out={key,uint16_t(parent),uint8_t(source),uint8_t(v.status),
             uint8_t(parent?buf.items[parent-1].depth+1:0),0,v.type,v.bits,v.object,0};
        if(v.status==ReadStatus::Fault)issues|=AttributeRead;
        if(is_clip(v.type)&&v.object && (v.object>UINT32_MAX-0xec||!memory.read(v.object+0xe8,out.cookie))){
            issues|=AttributeRead;out.status=uint8_t(ReadStatus::Fault);
        }
    }
    void table(Addr table,unsigned parent,AttrSource source) {
        uint32_t h[2]{};
        if(!memory.read(table,h)||h[0]>65535||(h[0] && (!h[1]||uint64_t(h[1])+h[0]*sizeof(Entry)>UINT32_MAX))){
            issues|=AttributeRead;return;
        }
        for(unsigned i=0;i<h[0];){
            Entry entries[32];
            unsigned n=h[0]-i;if(n>32)n=32;
            if(!memory.copy(memory.user,h[1]+i*8,entries,n*sizeof(Entry))){issues|=AttributeRead;return;}
            for(unsigned j=0;j<n;++j,++i) {
                if(!room())return;
                const auto p=entries[j];
                const auto value=source==Instance?object_value(memory,p.value):cell_value(memory,p.value);
                put(parent,p.name,source,value);
            }
        }
    }
    void array(Addr obj,unsigned parent) {
        // Array::get length (0x51e990), indexed copy (0x51ea3b..0x51ea8d).
        Addr data=0;uint16_t n=0;
        if(!memory.read(obj+0x20,data)||!memory.read(obj+0x24,n)||
            (n&&(!data||uint64_t(data)+sizeof(RawValue)*n>UINT32_MAX))){issues|=AttributeRead;return;}
        if(!room())return;
        put(parent,0,Length,Value{0,Int,n,ReadStatus::Ok});
        for(unsigned j=0;j<n;++j) {
            if(!room())return;
            RawValue raw{};
            if(!memory.read(data+j*16,raw)){issues|=AttributeRead;return;}
            auto v=from_raw(raw);
            if(v.type==Object&&v.object){
                auto ref=object_value(memory,v.object);v.status=ref.status;v.type=ref.type;
            }
            put(parent,uint16_t(j),Element,v);
        }
    }
    void children(Addr obj) {
        Addr child=0;
        if(!memory.read(obj+0xc8,child)){issues|=AttributeRead;return;}
        for(unsigned guard=0;child;++guard){
            if(!room())return;
            uint16_t name=0;Addr next=0;
            if(guard>=4096||child>UINT32_MAX-0xc0||!memory.read(child+0xb2,name)||
               !memory.read(child+0xbc,next)||next==child){issues|=AttributeRead;break;}
            if(name)put(0,name,Child,object_value(memory,child));
            child=next;
        }
        if(!(issues&(AttributeCap|AttributeTime))) table(obj+0x134,0,Instance);
    }
    void run(Addr obj) {
        if(!obj||obj>UINT32_MAX-0x140){issues|=AttributeRead;return;}
        if(!cfg.enabled) {
            // A targeted read must not enumerate unrelated actor or array fields.
            if(!cfg.resistances||!stats[0]||!room())return;
            Addr cell=0;
            const auto status=table_find(memory,obj+4,stats[0],cell);
            if(status==ReadStatus::Fault){issues|=AttributeRead;return;}
            if(status!=ReadStatus::Ok)return;
            const auto v=cell_value(memory,cell);
            if(v.status==ReadStatus::Fault){issues|=AttributeRead;return;}
            if(v.type!=Array||!v.object||v.object==obj)return;
            if(v.object>UINT32_MAX-0x26){issues|=AttributeRead;return;}
            put(0,stats[0],Own,v);
            array(v.object,1);
            return;
        }
        table(obj+4,0,Own);
        if(cfg.children&&!(issues&(AttributeCap|AttributeTime)))children(obj);
        if(!cfg.depth&&!cfg.children&&!cfg.stat_arrays&&!cfg.resistances)return;
        // Breadth first. Full direct fields take priority, and actor references
        // are always leaves. Follow only data objects and explicit child clips.
        for(unsigned i=0;i<count && !(issues&(AttributeCap|AttributeTime));++i) {
            auto& item=buf.items[i];const auto a=item.object;
            if(!a||a>UINT32_MAX-0x140||item.status!=uint8_t(ReadStatus::Ok))continue;
            const bool child=item.source==Child&&is_clip(item.type);
            bool stat=!item.parent&&item.name&&item.type==Array&&
                      ((cfg.resistances&&item.name==stats[0])||
                       (cfg.stat_arrays&&(item.name==stats[0]||item.name==stats[1]||item.name==stats[2])));
            if(!stat&&!child && (item.depth>=cfg.depth || (item.type!=Object&&item.type!=Array)))continue;
            bool cycle=a==obj;
            for(unsigned p=item.parent; p && !cycle;p=buf.items[p-1].parent)cycle=buf.items[p-1].object==a;
            if(cycle)continue;
            if(item.type==Array)array(a,i+1);
            if(!(issues&(AttributeCap|AttributeTime)))table(a+4,i+1,Own);
        }
    }
};
}

