#include "../src/native_text.hpp"
#include <cassert>
#include <cstring>

using namespace ct;
namespace {
constexpr Addr base=0x610000,field=0x10000,buffer=0x10400;
uint8_t bytes[0x1800]{};
Memory memory{nullptr,[](void*,Addr at,void* p,size_t n){
    if(at<field||uint64_t(at)+n>field+sizeof(bytes))return false;
    std::memcpy(p,bytes+at-field,n);return true;
}};
template<class T> void put(unsigned offset,T v){std::memcpy(bytes+offset,&v,sizeof v);}
void narrow(const std::string& s){
    put(0xc8,uint16_t(s.size()));put(0xf4,buffer);put(0xf8,0u);
    std::memcpy(bytes+buffer-field,s.c_str(),s.size()+1);
}
void wide(const std::u16string& s){
    put(0xc8,uint16_t(s.size()));put(0xf4,0u);put(0xf8,buffer);
    std::memcpy(bytes+buffer-field,s.c_str(),(s.size()+1)*2);
}
std::string sample(uint32_t type=0x40000,Addr address=field){
    static NativeText text;
    read_native_text(memory,address,type,base,text);
    std::string json;
    append_native_text(json,text);return json;
}
}

int main(){
    assert(gamer_tag_field("gamertag")&&gamer_tag_field("GamerTagBG"));
    assert(!gamer_tag_field("")&&!gamer_tag_field("goldbg"));
    const std::string failed=",\"native_text\":null",empty=",\"native_text\":\"\"";
    put(0,base+0x1cf3d8);
    assert(sample()==empty);
    wide(u"0");
    const auto zero=",\"native_text\":\"0\",\"numeric_text\":0";
    assert(sample()==zero&&sample()==zero);
    wide(u"9");assert(sample()==",\"native_text\":\"9\",\"numeric_text\":9");
    put(0xf8,0u);assert(sample()==empty); // stale length after SetText(null)
    wide(u"-2147483648");assert(sample()==",\"native_text\":\"-2147483648\",\"numeric_text\":-2147483648");
    narrow("2147483647");assert(sample()==",\"native_text\":\"2147483647\",\"numeric_text\":2147483647");
    narrow("2147483648");assert(sample()==",\"native_text\":\"2147483648\"");
    narrow("01");assert(sample()==",\"native_text\":\"01\"");
    narrow("-0");assert(sample()==",\"native_text\":\"-0\"");
    narrow("a\n\"\\\t");assert(sample()==",\"native_text\":\"a\\u000a\\\"\\\\\\u0009\"");
    narrow(u8"Jünk \U0001F603");assert(sample()==u8",\"native_text\":\"Jünk \U0001F603\"");
    wide(u"J\u00fcnk \U0001F603");assert(sample()==",\"native_text\":\"J\\u00fcnk \\ud83d\\ude03\"");
    put(0xc8,uint16_t(65));assert(sample()==",\"native_text\":\"J\\u00fcnk \\ud83d\\ude03\"");
    wide(std::u16string(1,char16_t(0xd800)));assert(sample()==failed);
    narrow("\xed\xa0\x80");assert(sample()==failed);
    narrow("\xc0\x80");assert(sample()==failed);
    narrow("\xf4\x90\x80\x80");assert(sample()==failed);
    narrow(std::string(800,'9'));assert(sample()==failed);
    narrow("ABC");put(0xc8,uint16_t(2));assert(sample()==failed);
    narrow("0");put(0xf8,buffer);assert(sample()==failed);
    put(0xf8,0u);put(0xf4,0xfffffff0u);assert(sample()==failed);
    assert(sample(Clip).empty());
    assert(sample(0x40000,UINT32_MAX)==failed);
    narrow("0");put(0,base+0x1cf468);assert(sample()==zero);
    put(0,base+0x1cf468+4);assert(sample()==failed);
    return 0;
}
