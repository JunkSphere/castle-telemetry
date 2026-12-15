#include "../src/captured.hpp"
#include <cassert>
#include <new>
using namespace ct;
int main(){
    alignas(Captured) unsigned char a[sizeof(Captured)],b[sizeof(Captured)];
    std::memset(a,0x79,sizeof a);std::memset(b,0x89,sizeof b);
    auto& x=*new(a) Captured;
    auto& y=*new(b) Captured;
    assert(same_value(x,y));
    x.bits=10;assert(same_value(x,y));
    x.status=y.status=uint8_t(ReadStatus::Ok);
    x.type=y.type=Int;assert(!same_value(x,y));
    y.bits=10;assert(same_value(x,y));
    x.type=y.type=String;x.string_status=y.string_status=1;
    x.text[0]='x';assert(!same_value(x,y));
    y.text[0]='x';assert(same_value(x,y));
    y.string_status=2;assert(!same_value(x,y));
    x.type=y.type=Clip;x.uid=47;assert(!same_value(x,y));
    y.uid=47;assert(same_value(x,y));
    y.cookie=14;assert(!same_value(x,y));
}
