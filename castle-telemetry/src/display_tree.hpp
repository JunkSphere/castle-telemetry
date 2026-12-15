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
};
static_assert(sizeof(DrawNode)==44 && offsetof(DrawNode,matrix)==16);
constexpr unsigned DrawPage=28, DrawLimit=UINT16_MAX, DrawLevels=48;
enum DrawBits : uint16_t { DrawClip=1, DrawVisible=2, DrawGame=4, DrawLevel=8, DrawActor=16 };
enum DrawStatus : unsigned { DrawEnd=1, DrawPartial=2, DrawWorldOnly=4 };
struct DrawBase {
    uint32_t type,unused;
    int32_t depth;
    uint8_t padding[16];
    float matrix[6];
    uint8_t rest[0xb0-0x4c];
    uint16_t id,name,raw_b4,origin;
    uint32_t flags;
    Addr next;
};
static_assert(offsetof(DrawBase,matrix)==0x34-0x18 && offsetof(DrawBase,id)==0xb0-0x18 && sizeof(DrawBase)==0xc0-0x18);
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
        std::memcpy(node.matrix,b.matrix,sizeof(node.matrix));
        for(auto f:node.matrix)if(!std::isfinite(f)||std::fabs(f)>1e8f)return status|DrawPartial;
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
inline std::string draw_hex(const DrawNode* rows,unsigned count) {
    static constexpr char digits[]="0123456789abcdef";
    std::string result;
    if(count>DrawPage)return result;
    const auto bytes=reinterpret_cast<const uint8_t*>(rows);
    result.resize(2*count*sizeof(DrawNode));
    for(size_t i=0;i<sizeof(DrawNode)*count;++i){
        result[2*i]=digits[bytes[i]>>4];
        result[2*i+1]=digits[bytes[i]&15];
    }
    return result;
}
}

