#pragma once
#include "core.hpp"
namespace ct {
struct Captured {
    uint32_t type=Undefined,bits=0,object=0,cookie=0;
    uint64_t uid=0;
    uint8_t status=0,string_status=0;uint16_t pad=0;
    char text[80]{};
};
// Compare precisely the fields serialized by value(). Captured contains
// alignment padding, which is not deterministic between stack frames.
inline bool same_value(const Captured& a,const Captured& b) {
    if(a.status!=b.status||a.type!=b.type)return false;
    if(a.status!=uint8_t(ReadStatus::Ok))return true;
    if(a.bits!=b.bits)return false;
    if(a.type==String)return a.string_status==b.string_status && !std::strcmp(a.text,b.text);
    return !is_object(a.type)||(a.object==b.object&&a.cookie==b.cookie&&a.uid==b.uid);
}
}
