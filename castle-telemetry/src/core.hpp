#pragma once
#include <atomic>
#include <cstdint>
#include <cstddef>
#include <cstring>

namespace ct {
using Addr = uint32_t;
constexpr uint32_t Undefined=0x80000000u, Object=1, Bool=2, Int=4, String=8, Float=16;
constexpr uint32_t Scene=0x40, Array=0x80, Clip=0x400;
struct RawValue { uint32_t object, type, reserved, payload; };
static_assert(sizeof(RawValue)==16, "PC temporary values are 16 bytes");
struct Cell { uint32_t object, type, payload; };
static_assert(sizeof(Cell)==12, "PC property cells are 12 bytes");
struct Entry { uint16_t name, padding; uint32_t value; };
enum class ReadStatus : uint8_t { Missing=0, Ok=1, Fault=2, Unsupported=3 };
struct Value { uint32_t object=0, type=Undefined, bits=0; ReadStatus status=ReadStatus::Missing; };
struct Memory {
    void* user;
    bool (*copy)(void*, Addr, void*, size_t);
    template<class T> bool read(Addr a,T& x) const {
        if(a<0x10000u || a>UINT32_MAX-sizeof(T)) return false;
        return copy(user,a,&x,sizeof(T));
    }
};
inline bool is_clip(uint32_t t) { return t==Clip || t==Scene; }
inline bool is_object(uint32_t t) { return (t&0x7c6c1u)!=0 || t==0x1000 || t==0x2000; }
inline Value from_raw(RawValue r) { return {is_object(r.type)?r.object:0,r.type,r.payload,ReadStatus::Ok}; }
// Returns the stored pointer. Object dictionaries contain Cell*, instance tables Object*.
inline ReadStatus table_find(const Memory& m, Addr table, uint16_t id, Addr& out) {
    uint32_t h[2]; out=0;
    if(!id) return ReadStatus::Missing;
    if(!m.read(table,h) || h[0]>65535) return ReadStatus::Fault;
    int lo=0,hi=static_cast<int>(h[0])-1;
    while(lo<=hi) {
        int mid=lo+(hi-lo)/2; Entry e{};
        uint64_t a=uint64_t(h[1])+uint32_t(mid)*8;
        if(a>UINT32_MAX || !m.read(static_cast<Addr>(a),e)) return ReadStatus::Fault;
        if(e.name==id) { out=e.value; return out?ReadStatus::Ok:ReadStatus::Fault; }
        if(e.name<id) lo=mid+1; else hi=mid-1;
    }
    return ReadStatus::Missing;
}
inline Value cell_value(const Memory& m,Addr a) {
    Cell c{}; Value v;
    if(!m.read(a,c)) {v.status=ReadStatus::Fault;return v;}
    v={c.object,c.type,c.payload,ReadStatus::Ok};
    if(c.type==Object) {
        if(!c.object) v.type=Undefined;
        else if(c.object>UINT32_MAX-0x18 || !m.read(c.object+0x18,v.type)) v.status=ReadStatus::Fault;
    }
    if(!is_object(v.type))v.object=0;
    return v;
}
inline Value object_value(const Memory& m,Addr a) {
    Value v{a,Undefined,0,ReadStatus::Ok};
    if(!a || a>UINT32_MAX-0x18 || !m.read(a+0x18,v.type)) v.status=ReadStatus::Fault;
    return v;
}
inline Value member(const Memory& m,Addr obj,uint16_t id) {
    Value v; if(!obj||!id) return v;
    if(obj>UINT32_MAX-0x140){v.status=ReadStatus::Fault;return v;}
    Addr a=0; auto s=table_find(m,obj+4,id,a);
    if(s==ReadStatus::Ok) return cell_value(m,a);
    if(s==ReadStatus::Fault) {v.status=s;return v;}
    uint32_t type=0;
    if(!m.read(obj+0x18,type)) {v.status=ReadStatus::Fault;return v;}
    if(!is_clip(type)) return v;
    Addr ch=0;
    if(!m.read(obj+0xc8,ch)) {v.status=ReadStatus::Fault;return v;}
    for(unsigned guard=0;ch && guard<4096;++guard) {
        uint16_t name=0; Addr next=0;
        if(ch>UINT32_MAX-0xc0 || !m.read(ch+0xb2,name) || !m.read(ch+0xbc,next)) {v.status=ReadStatus::Fault;return v;}
        if(name==id) return object_value(m,ch);
        if(next==ch) {v.status=ReadStatus::Fault;return v;}
        ch=next;
    }
    if(ch) {v.status=ReadStatus::Fault;return v;}
    s=table_find(m,obj+0x134,id,a);
    if(s==ReadStatus::Ok) return object_value(m,a);
    v.status=s;return v;
}
inline bool integer(Value v,int32_t& n) {
    if(v.status!=ReadStatus::Ok) return false;
    if(v.type==Int) {n=static_cast<int32_t>(v.bits);return true;}
    if(v.type==Bool) {n=(v.bits&255)!=0;return true;}
    if(v.type==Float) {
        float f;std::memcpy(&f,&v.bits,4);
        if(!(f>=-2147483648.0f && f<2147483648.0f)) return false;
        n=static_cast<int32_t>(f);return true;
    }
    return false;
}
inline uint32_t hash_name(const char* s) {
    uint32_t h=2166136261u;for(;*s;++s){h^=static_cast<unsigned char>(*s);h*=16777619u;}return h;
}
// Bounded MPSC queue. Producers never wait for the disk thread or reserve a slot they cannot publish.
template<class T,uint32_t N> class Ring {
    static_assert((N&(N-1))==0,"power of two");
    struct Slot { std::atomic<uint32_t> sequence; T value; };
    Slot slots[N];
    alignas(64) std::atomic<uint32_t> enqueue{0};
    alignas(64) uint32_t dequeue=0;
public:
    Ring(){for(uint32_t i=0;i<N;++i)slots[i].sequence.store(i,std::memory_order_relaxed);}
    bool push(const T& value) {
        uint32_t pos=enqueue.load(std::memory_order_relaxed);
        for(unsigned retry=0;retry<8;++retry) {
            auto& s=slots[pos&(N-1)];uint32_t seq=s.sequence.load(std::memory_order_acquire);
            int32_t d=static_cast<int32_t>(seq-pos);
            if(d<0) return false;
            if(d==0 && enqueue.compare_exchange_weak(pos,pos+1,std::memory_order_relaxed)) {
                s.value=value;s.sequence.store(pos+1,std::memory_order_release);return true;
            }
            if(d>0)pos=enqueue.load(std::memory_order_relaxed);
        }
        return false;
    }
    bool pop(T& value) {
        auto& s=slots[dequeue&(N-1)];
        if(s.sequence.load(std::memory_order_acquire)!=dequeue+1)return false;
        value=s.value;s.sequence.store(dequeue+N,std::memory_order_release);++dequeue;return true;
    }
};
struct WeaponTrace {
    uint64_t stat_tick=0,draw_tick=0;
    int32_t stat=0;
    uint16_t draw_frame=0;
};
struct Identity {
    Addr object=0;uint32_t cookie=0;uint64_t uid=0;
    bool active_known=false,active=false,pending_new=false;
    // Stored by UID. A recycled clip starts without a walk witness.
    uint64_t walk_tick=0,reset_tick=0,actor_tick=0;
    uint16_t walk_priority=0;
    WeaponTrace weapons{};
    uint32_t observed_potion_uses=0;
    uint16_t family=0; // interned first argument of f_NewEnemy for this UID only
};
inline bool needs_new_identity(const Identity& x,Addr obj,uint32_t cookie,bool known,bool active) {
    return x.object!=obj || x.cookie!=cookie || !x.uid || (known&&active&&x.active_known&&!x.active);
}
}
