#pragma once
#include "captured.hpp"
#include <string>

namespace ct {
// Fits in the recorder's existing Event payload. Do not truncate text or
// retain any pointer into the game when passing data to the writer thread.
struct NativeText {
    enum Encoding : uint8_t { Absent, Unavailable, Bytes, Wide } encoding=Absent;
    uint16_t length=0;
    uint16_t units[700]{};
};
struct DisplaySample {
    Captured text,id;
    NativeText native;
};
static_assert(sizeof(DisplaySample)<=1664);

inline bool gamer_tag_field(const char* name){
    // MAIN has both gamertag and a drop-shadow duplicate gamertagbg.
    const char* prefix="gamertag";
    while(*prefix){
        const char c=*name++;
        if((c>='A'&&c<='Z'?c-'A'+'a':c)!=*prefix++)return false;
    }
    return true;
}

template<class Unit>
inline bool read_text_units(const Memory& m,Addr at,unsigned length,NativeText& out){
    // Markup may have been stripped after computing the source length. Stop
    // at the actual NUL and never copy past it based on the source length.
    for(unsigned i=0;i<=length&&i<sizeof(out.units)/sizeof(*out.units);++i){
        Unit c=0;
        if(at>UINT32_MAX-sizeof(Unit)||!m.read(at,c))return false;
        if(!c){
            out.length=uint16_t(i);
            out.encoding=sizeof(Unit)==2?NativeText::Wide:NativeText::Bytes;
            return true;
        }
        out.units[i]=c;
        at+=sizeof(Unit);
    }
    return false;
}

// PC build, RVAs relative to the verified executable. SetTextNumeric
// (0x1046d0) calls vtable +0x84. The wide setter (0x125d70) stores the
// length at +0xc8 and UTF-16 pointer at +0xf8. SetTextboxAsInteger uses
// +0x88 and the UTF-8 buffer at +0xf4. The native renderer (0x126d30)
// consumes these fields directly, independently of the AS dictionary.
inline void read_native_text(const Memory& m,Addr obj,uint32_t type,uintptr_t base,NativeText& out) {
    out.length=0;
    out.encoding=NativeText::Absent;
    if(type!=0x40000u)return;
    out.encoding=NativeText::Unavailable;
    if(obj>UINT32_MAX-0xfc||!base||base>UINT32_MAX-0x1cf468u)return;
    Addr vt=0,buffers[2]{};
    uint16_t length=0;
    if(!m.read(obj,vt)||(vt!=base+0x1cf3d8u&&vt!=base+0x1cf468u)||
       !m.read(obj+0xc8,length)||!m.read(obj+0xf4,buffers))return;
    if(buffers[0]&&buffers[1])return;
    if(buffers[0])read_text_units<uint8_t>(m,buffers[0],length,out);
    else if(buffers[1])read_text_units<uint16_t>(m,buffers[1],length,out);
    else out.encoding=NativeText::Bytes; // Both cleared, even if length is stale.
}

// Writer only. Never replace malformed bytes with invented characters.
inline bool valid_display_utf8(const NativeText& text){
    for(unsigned i=0;i<text.length;){
        unsigned c=text.units[i++];
        if(c<0x80)continue;
        if(c<0xc2||c>0xf4)return false;
        const unsigned extra=c<0xe0?1:c<0xf0?2:3;
        if(i+extra>text.length)return false;
        unsigned scalar=c&(0x3fu>>extra);
        for(unsigned j=0;j<extra;++j){
            const unsigned b=text.units[i++];
            if((b&0xc0)!=0x80)return false;
            scalar=(scalar<<6)|(b&0x3f);
        }
        if((extra==2&&scalar<0x800)||(extra==3&&scalar<0x10000)||
           (scalar>=0xd800&&scalar<=0xdfff)||scalar>0x10ffff)return false;
    }
    return true;
}

inline bool valid_display_utf16(const NativeText& text){
    for(unsigned i=0;i<text.length;++i){
        const auto c=text.units[i];
        if(c<0xd800||c>0xdfff)continue;
        if(c>0xdbff||++i>=text.length||text.units[i]<0xdc00||text.units[i]>0xdfff)return false;
    }
    return true;
}

// Only %d/%i outputs qualify for the numeric view. Preserve all other
// strings unchanged, including leading zeroes, blanks and punctuation.
inline bool decimal_text(const NativeText& text,int32_t& out) {
    const unsigned n=text.length;
    if(!n||n>11)return false;
    const auto* chars=text.units;
    const bool minus=chars[0]=='-';
    if(n==unsigned(minus)||(chars[minus]=='0'&&(minus||n!=1)))return false;
    int64_t number=0;
    for(unsigned i=unsigned(minus);i<n;++i){
        if(chars[i]<'0'||chars[i]>'9')return false;
        number=number*10+(chars[i]-'0');
    }
    if(minus)number=-number;
    if(number<INT32_MIN||number>INT32_MAX)return false;
    out=int32_t(number);
    return true;
}

inline void append_native_text(std::string& out,const NativeText& text){
    if(text.encoding==NativeText::Absent)return;
    out+=",\"native_text\":";
    if(text.encoding==NativeText::Unavailable||
       !(text.encoding==NativeText::Bytes?valid_display_utf8(text):valid_display_utf16(text))){
        out+="null";return;
    }
    out+='"';
    for(unsigned i=0;i<text.length;++i){
        const auto c=text.units[i];
        if(c=='"'||c=='\\'){out+='\\';out+=char(c);}
        else if(c<32||(text.encoding==NativeText::Wide&&c>=127)){
            static constexpr char hex[]="0123456789abcdef";
            out+="\\u";
            for(int shift=12;shift>=0;shift-=4)out+=hex[(c>>shift)&15];
        }else out+=char(c);
    }
    out+='"';
    int32_t number=0;
    if(decimal_text(text,number))out+=",\"numeric_text\":"+std::to_string(number);
}
}
