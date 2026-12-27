#include "../src/clip_trace.hpp"
#include <cassert>

using namespace ct;
namespace {
constexpr Addr VM=0x10000,Root=0x14000,Actor=0x15000,Child=0x16000,Second=0x17000;
uint8_t image[0x20000]{};
bool copy(void*,Addr at,void* to,size_t n){
    if(at>=sizeof(image)||n>sizeof(image)-at)return false;
    std::memcpy(to,image+at,n);return true;
}
const Memory memory{nullptr,copy};
template<class T> void put(Addr at,T v){
    assert(at<sizeof(image)&&sizeof(v)<=sizeof(image)-at);
    std::memcpy(image+at,&v,sizeof(v));
}
void clip(Addr o,Addr parent,uint32_t life,int depth){
    put(o+0x18,Clip);put(o+0xc4,parent);put(o+0xe8,life);put(o+0x104,VM);
    put(o+0x20,depth);put(o+0xb0,uint16_t(99));put(o+0xf2,uint16_t(2));
}
ClipSample sample(Addr o){
    ClipSample s{};
    assert(clip_sample(memory,VM,o,s));
    return s;
}
}
int main(){
    clip(Actor,Root,100,7);clip(Child,Actor,200,-17);clip(Second,Actor,300,3);
    ClipTrace t;
    t.begin(10,Actor,100,50);
    assert(t.live(50,sample(Actor)));
    assert(clip_belongs(memory,VM,Root,Actor,Child,t.issues));
    assert(!clip_belongs(memory,VM,Root,Actor,Root,t.issues));
    auto actor=sample(Actor);
    auto outer=t.open(ClipSource::Advance,actor,2,0,0);
    auto first=t.open(ClipSource::Receiver,sample(Child),2,7,101);
    std::strcpy(t.rows[1].name,"onEnterFrame");
    auto jump=t.open(ClipSource::Receiver,actor,2,8,102);
    put(Actor+0xf2,uint16_t(9));actor=sample(Actor);
    t.close(jump,&actor,9);
    // A replacement occupies the original depth and address on return.
    clip(Child,Actor,201,-17);
    auto replacement=sample(Child);
    t.close(first,&replacement,9);
    assert(t.issues==ClipDetached&&!t.rows[1].paired);
    auto second=sample(Second);
    auto other=t.open(ClipSource::Advance,second,9,0,0);
    auto counter=t.open(ClipSource::Write,actor,9,17,0,42);
    put(VM+0x2718,3u);put(VM+0x2618+3*4,Second);
    put(VM+0x2ea4,4u);put(VM+0x2e24+4*4,0x18000u);put(0x18018,0x200u);
    clip_vm_sample(memory,VM,Root,Actor,t.rows[4]);
    assert(t.rows[4].vm_scope.object==Second&&t.rows[4].function==0x18000);
    put(VM+0x2718,64u);put(VM+0x2ea4,32u);
    clip_vm_sample(memory,VM,Root,Actor,t.rows[3]);
    assert(!t.rows[3].vm_scope.object&&!t.rows[3].function);
    t.close(counter,&actor,9);
    t.close(other,&second,9);
    t.close(outer,&actor,9);
    assert(t.top==0&&t.used==5&&t.rows[0].end==9);
    assert(t.rows[2].parent==t.rows[1].begin&&t.rows[2].after==9);
    assert(t.rows[4].parent==t.rows[3].begin&&t.rows[4].begin==t.rows[4].end);
    assert(t.rows[1].end<t.rows[4].begin);
    ClipPage page{};
    t.page(page,0);
    std::string json;
    append_clip_trace(json,50,page);
    for(auto token:{"\"after\":null","\"actor_after\":9","\"depth\":-17","\"write_order\":42",
                    "\"coverage\":\"partial\"","\"method\":\"onEnterFrame\"","\"call\":101"})
        assert(json.find(token)!=std::string::npos);
    t.begin(11,Actor,100,50);
    assert(!t.live(51,actor)&&t.issues==ClipLife);
    t.begin(12,Actor,101,50);
    assert(!t.live(50,actor));
    t.begin(13,0,0,0);
    assert(t.issues==ClipMissing);
    t.begin(14,Actor,100,50);
    put(Child+0xc4,Child);
    assert(!clip_belongs(memory,VM,Root,Actor,Child,t.issues)&&(t.issues&ClipDepth));
    put(Child+0x104,VM+1);
    assert(!clip_belongs(memory,VM,Root,Actor,Child,t.issues));
    assert(!clip_sample(memory,VM,Child,replacement));
    assert(!clip_belongs(memory,VM,Root,Actor,UINT32_MAX,t.issues)&&(t.issues&ClipRead));
    t.begin(15,Actor,100,50);
    for(unsigned i=0;i<ClipLimit+3;++i){
        auto s=t.open(ClipSource::Argument,actor,9,7,0);
        t.close(s,&actor,9);
    }
    assert(t.issues==ClipOverflow&&t.used==ClipLimit&&t.omitted==3);
    t.page(page,ClipsPerPage);
    assert(page.used==ClipsPerPage&&page.first==ClipsPerPage&&page.rows[0].begin==2*ClipsPerPage+1);
    t.begin(16,Actor,100,50);
    auto fresh=t.open(ClipSource::Advance,actor,9,0,0);
    t.close(outer,&actor,9);
    assert(t.top==1&&!t.issues);
    t.close(fresh,&actor,9);
    assert(t.top==0&&t.order==2);
}
