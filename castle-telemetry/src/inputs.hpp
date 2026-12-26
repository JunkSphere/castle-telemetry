#pragma once
#include "core.hpp"
#include <cmath>
namespace ct {
// No native getters are invoked. Failed/missing reads remain unknown, never released.
struct InputRoute {uint8_t port,kind;};
#include "input_routes.inc"
struct InputBits {
    uint32_t known[5]{},down[5]{},queried_true[5]{},queried_false[5]{};
    uint32_t queries=0,invalid=0;
    void observed(unsigned code,bool value) {
        ++queries;if(code<1||code>150){++invalid;return;}
        const unsigned word=(code-1)/32,mask=1u<<((code-1)%32);
        if(value)queried_true[word]|=mask;else queried_false[word]|=mask;
    }
};
inline bool input_binding(const Memory& m,Addr tree,uint32_t key,bool& down) {
    Addr head=0,node=0;if(!m.read(tree,head)||!head||!m.read(head+4,node))return false;
    for(unsigned n=0;n<64&&node&&node!=head;++n) {
        struct Node {Addr left,parent,right;uint8_t color,nil;uint16_t pad;uint32_t key;Addr value;} v{};
        if(!m.read(node,v)||v.nil)return false;
        if(key==v.key) {uint8_t flags[3]{};if(!v.value||!m.read(v.value+12,flags))return false;down=(flags[0]&1)&&(flags[2]&1);return true;}
        node=key<v.key?v.left:v.right;
    }
    return false;
}
inline bool input_key(const Memory& m,Addr pool,unsigned code,bool& down) {
    if(code<1||code>150||!pool||pool>UINT32_MAX-0xb00)return false;
    auto r=InputRoutes[code-1];if(r.kind==9)return false;
    Addr ctx=pool+r.port*0x278,flash=ctx+8;
    if(!r.kind)return input_binding(m,ctx+0x14,code,down);
    bool walk=r.kind>=5;unsigned direction=(r.kind-1)%4;
    Addr pad=0;uint32_t axis=0;uint8_t gated=0,flags=0;float threshold=0,value=0;
    unsigned cfg=walk?0x2c:0x18, component=(direction==1||direction==3)?4:0;
    if(!m.read(flash+8,pad)||!pad||pad>UINT32_MAX-0x100||!m.read(flash+cfg,axis)||
       !m.read(flash+cfg+4,gated)||!m.read(flash+cfg+8+component,threshold)||!m.read(pad+0x23,flags))return false;
    if(axis<2&&!m.read(pad+0xec+8*axis+component,value))return false;
    if(!std::isfinite(value)||!std::isfinite(threshold))return false;
    if(flags>=0x80||(gated&&!(value>threshold||-threshold>value)))value=0;
    // Game coordinates: up tests positive Y, down negative Y.
    down=(direction==0||direction==3)?value<0:value>0;
    if(!walk&&!down) {
        constexpr unsigned offsets[]={0x78,0xa8,0x90,0xc0};
        uint8_t bits[3]{};if(!m.read(flash+offsets[direction],bits))return false;
        down=(bits[0]&1)&&(bits[2]&1);
    }
    return true;
}
inline InputBits input_snapshot(const Memory& m,Addr pool) {
    InputBits out;
    for(unsigned code=1;code<=150;++code) {
        bool down=false;if(input_key(m,pool,code,down)) {
            unsigned word=(code-1)/32,bit=(code-1)%32;out.known[word]|=1u<<bit;
            if(down)out.down[word]|=1u<<bit;
        }
    }
    return out;
}
constexpr const char* InputNames[20]={"start","accept","back","select","left","up","right","down","walk_left","walk_up","walk_right","walk_down","punch1","punch2","jump","projectile","shield","magic","l2","r2"};
constexpr const char* AppearanceNames[16]={"p_type","e_type","helmet","shield","charcolor","emblem","weapon","npc","human","port","player_num","beefy","instance_name","boss_meter","spawn_family","boss"};
}
