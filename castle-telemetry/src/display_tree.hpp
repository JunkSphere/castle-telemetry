#pragma once
#include "core.hpp"
#include <cmath>
#include <cstring>
#include <string>
namespace ct {
// A page owns its records. No game pointers or strings leave the game thread.
// Nodes are in preorder. Each parent is the one-based index on this tick.
struct DrawNode {
    uint16_t parent, symbol;
    int32_t depth;
    uint16_t frame, total, raw_b4, flags;
    float matrix[6]; // raw engine a,d,b,c,tx,ty
    uint32_t life; // same allocation cookie as the actor path, clips only
    // These extra members are private queue data. Emit them in a sparse
    // parallel field, leaving the compact node stream unchanged.
    int16_t channels[8];
    uint32_t colour_fault;
};
static_assert(offsetof(DrawNode,channels)==44 && sizeof(DrawNode)==64 && offsetof(DrawNode,matrix)==16);
constexpr unsigned DrawPage=26, DrawLimit=UINT16_MAX, DrawLevels=48;
enum DrawBits : uint16_t { DrawClip=1, DrawVisible=2, DrawGame=4, DrawLevel=8, DrawActor=16 };
enum DrawStatus : unsigned { DrawEnd=1, DrawPartial=2, DrawWorldOnly=4 };
struct DrawBase {
    uint32_t type,unused;
    int32_t depth;
    uint8_t padding[16];
    float matrix[6];
    uint8_t gap[0x78-0x4c];
    Addr colour;
    uint8_t rest[0xb0-0x7c];
    uint16_t id,name,raw_b4,origin;
    uint32_t flags;
    Addr next;
};
static_assert(offsetof(DrawBase,colour)==0x78-0x18);
static_assert(offsetof(DrawBase,matrix)==0x34-0x18 && offsetof(DrawBase,id)==0xb0-0x18 && sizeof(DrawBase)==0xc0-0x18);
// The current simulation endpoint, not the previous render interpolation
// sample at +0x7c. The accessor at RVA 116d40 returns the shared identity
// if there is no object. RVA 117760 reads signed RGB multipliers followed
// by RGB offsets and then the alpha multiplier and offset, in 255ths.
constexpr int16_t neutral_colour[8]={255,255,255,0,0,0,255,0};
inline void sample_colour(const Memory& m,Addr ptr,DrawNode& n) {
    if(!ptr)std::memcpy(n.channels,neutral_colour,sizeof(n.channels));
    else if(ptr<0x10000||ptr>UINT32_MAX-0x30||!m.read(ptr+0x20,n.channels))n.colour_fault=1;
}
struct DrawClipTail {
    Addr parent,first;
    uint8_t padding[0xe8-0xcc];
    uint32_t life;
    uint8_t visibility,unused[5];
    uint16_t frame,total;
};
static_assert(offsetof(DrawClipTail,frame)==0xf2-0xc4);
// The level movie normally contains several siblings of game. The world
// pointer alone misses them. Only use the holder if ancestry proves the link.
inline Addr verified_level(const Memory& m,Addr game,Addr holder) {
    if(holder && game && holder!=game) {
        Addr p=game;
        for(unsigned i=0;i<8;++i) {
            if(!p||p>UINT32_MAX-0x140||!m.read(p+0xc4,p))break;
            if(p==holder)return p;
        }
    }
    return game;
}
// Validate a map using the same parent proof as a level. In particular,
// reject stale loader aliases during a scene transition.
inline bool verified_map(const Memory& m,Addr loader,Addr map) {
    return loader && map && loader!=map && verified_level(m,map,loader)==loader;
}
// A resolved member is only a candidate. Prove it is in this world's
// native parent chain before including any outer layers.
inline Addr level_source(const Memory& m,Addr game,Addr holder,Addr loader) {
    const Addr outer=verified_level(m,game,loader);
    if(outer!=game)return outer;
    return verified_level(m,game,holder);
}
// Iterate without recursive stack growth. Never assume an unnamed child is
// an actor. A shape has no movie tail, playhead or script visibility field.
template<class Skip,class Expired,class Write,class Sample>
unsigned walk_sampled(const Memory& m,Addr game,Addr holder,Skip skip,Expired expired,Write write,Sample sample) {
    if(!game)return DrawPartial;
    struct Pending {Addr object,next;uint16_t index;};
    Pending stack[DrawLevels]{};
    Addr current=verified_level(m,game,holder);
    unsigned status=current==game ? unsigned(DrawWorldOnly):0u;
    unsigned depth=0,count=0,visited=0;
    bool anchor=false;
    while(current){
        if(visited++>=DrawLimit || (!(visited%16)&&expired()))return status|DrawPartial;
        if(current<0x10000||current>UINT32_MAX-0x140)return status|DrawPartial;
        DrawBase b{};
        if(!m.read(current+0x18,b))return status|DrawPartial;
        Addr next=depth?b.next:0;
        if(current==next)return status|DrawPartial;
        DrawNode node{};
        node.parent=depth?stack[depth-1].index:0;
        node.symbol=depth?b.id:0;
        node.depth=b.depth;
        node.raw_b4=b.raw_b4;
        node.flags=DrawVisible;
        if(!depth)node.flags|=DrawLevel;
        if(current==game){node.flags|=DrawGame;anchor=true;}
        // The native matrix accessor (RVA 0x116ca0) returns shared identity
        // when +0xb8 bit 0 is clear. The unused in-object bytes may still
        // belong to a previous placement, even on an ordinary vector shape.
        if(b.flags&1u){
            std::memcpy(node.matrix,b.matrix,sizeof(node.matrix));
            for(auto f:node.matrix)if(!std::isfinite(f)||std::fabs(f)>1e8f)return status|DrawPartial;
        } else {
            node.matrix[0]=node.matrix[1]=100.f;
        }
        Addr child=0;
        if(is_clip(b.type)){
            DrawClipTail c{};
            if(!m.read(current+0xc4,c))return status|DrawPartial;
            if(depth&&c.parent!=stack[depth-1].object)return status|DrawPartial;
            node.flags|=DrawClip;
            node.life=c.life;
            if(!(c.visibility&0x80))node.flags&=~DrawVisible;
            if(c.total&&c.frame<=c.total){
                node.frame=c.frame?c.frame:1;
                node.total=c.total;
            }
            if(depth&&current!=game&&skip(current,b.name,stack[depth-1].object==game))
                node.flags|=DrawActor;
            else child=c.first;
        } else if(!depth||current==game) return status|DrawPartial;
        if(!(node.flags&DrawActor)){
            sample_colour(m,b.colour,node);
            sample(current,b,node,count);
            if(!write(node))return status|DrawPartial;
            ++count;
        }
        if(child) {
            if(depth>=DrawLevels)return status|DrawPartial;
            for(unsigned i=0;i<depth;++i)if(child==stack[i].object)return status|DrawPartial;
            if(child==current)return status|DrawPartial;
            stack[depth++]={current,next,uint16_t(count)};
            current=child;
        } else {
            current=next;
            while(!current&&depth)current=stack[--depth].next;
        }
    }
    return status|(anchor?0u:unsigned(DrawPartial));
}
// Writer only. Self-contained pages allow seeking straight to any tick and
// prevent a missing page from contaminating the next tick. Existing zstd
// compression operates across pages. Keep exact IEEE-754 bits.
template<class Skip,class Expired,class Write>
unsigned walk_level(const Memory& m,Addr game,Addr holder,Skip skip,Expired expired,Write write){
    return walk_sampled(m,game,holder,skip,expired,write,[](Addr,const DrawBase&,const DrawNode&,unsigned){});
}
inline void draw_bytes(std::string& out,const void* ptr,size_t len) {
    static constexpr char digits[]="0123456789abcdef";
    const auto* bytes=static_cast<const uint8_t*>(ptr);
    for(size_t i=0;i<len;++i){
        out+=digits[bytes[i]>>4];out+=digits[bytes[i]&15];
    }
}
inline std::string draw_hex(const DrawNode* rows,unsigned count) {
    std::string out;
    if(count>DrawPage)return out;
    out.reserve(88*count);
    for(unsigned i=0;i<count;++i)draw_bytes(out,rows+i,44);
    return out;
}
inline std::string colour_hex(const DrawNode* rows,unsigned count) {
    std::string out;
    if(count>DrawPage)return out;
    for(unsigned i=0;i<count;++i){
        const auto& n=rows[i];
        if(!n.colour_fault&&!std::memcmp(n.channels,neutral_colour,sizeof(n.channels)))continue;
        const uint8_t key=uint8_t(i|(n.colour_fault?0x80:0));
        draw_bytes(out,&key,1);
        if(!n.colour_fault)draw_bytes(out,n.channels,sizeof(n.channels));
    }
    return out;
}
}
