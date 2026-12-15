#pragma once
#include "core.hpp"

namespace ct {
// Detached, ordered samples from direct MovieClip dictionary writes.
// Pages bound queue cost, not the number of changes in a tick.
struct WriteCell {
    uint32_t type,bits,object,cookie;
    ReadStatus status;
};
struct PropertyWrite {
    uint64_t order,qpc,uid;
    uint16_t key;
    WriteCell before,after;
};
constexpr unsigned WritesPerPage=22;
static_assert(sizeof(PropertyWrite)*WritesPerPage<=1664,"fits the existing detached event");
struct TickWrites {
    uint64_t order=0;
    unsigned used=0;
    uint32_t issues=0;
    PropertyWrite rows[WritesPerPage]{};
    void begin(){order=0;used=0;issues=0;}
};
inline bool changed(const WriteCell& a,const WriteCell& b) {
    if(a.status==ReadStatus::Fault||b.status==ReadStatus::Fault)return false;
    if(a.status!=b.status||a.type!=b.type)return true;
    if(is_object(a.type))return a.object!=b.object||a.cookie!=b.cookie;
    if(a.type==Bool)return bool(a.bits&255)!=bool(b.bits&255);
    return a.type!=Undefined&&a.bits!=b.bits;
}
// Read a property cell only. Never run a game getter or resolve a child
// with the same name when the direct field does not exist.
inline WriteCell write_cell(const Memory& m,Addr obj,uint16_t key) {
    Addr ptr=0;
    auto status=table_find(m,obj+4,key,ptr);
    if(status!=ReadStatus::Ok)return {0,0,0,0,status};
    const auto v=cell_value(m,ptr);
    WriteCell result{v.type,v.bits,v.object,0,v.status};
    if(v.object&&is_clip(v.type)&&
       (v.object>UINT32_MAX-0xec||!m.read(v.object+0xe8,result.cookie)))result.status=ReadStatus::Fault;
    return result;
}
}
