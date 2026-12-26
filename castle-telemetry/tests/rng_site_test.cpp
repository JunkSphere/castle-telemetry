#include "../src/rng_core.hpp"
#include "../src/rng_site.hpp"
#include "../src/identity_cache.hpp"
#include <cassert>
#include <vector>

using namespace ct;

namespace {
constexpr Addr VM=0x10000,Root=0x14000,A=0x15000,B=0x16000;
constexpr Addr Function=0x17000,Code=0x18000,Opcode=0x19000;
constexpr uint16_t Active=5;
uint8_t image[0x30000]{};
bool copy(void*,Addr at,void* to,size_t n){
    if(at>=sizeof(image)||n>sizeof(image)-at)return false;
    std::memcpy(to,image+at,n);return true;
}
const Memory memory{nullptr,copy};
template<class T> void put(Addr at,T v){
    assert(at<sizeof(image)&&sizeof(v)<=sizeof(image)-at);
    std::memcpy(image+at,&v,sizeof(v));
}
void receiver(Addr o,uint32_t type,uint32_t cookie){
    put(o+0x18,type);put(o+0xe8,cookie);
    put(o+0x104,VM);put(o+0x108,VM);
    put(o+4,1u);put(o+8,o+0x180);put(o+0x180,Entry{Active,0,o+0x200});
    put(o+0x200,Cell{0,Bool,1});
}
void function(const std::vector<uint8_t>& bytes,Addr code=Code){
    put(Function+0x18,0x200u);put(Function+0x22,uint16_t(bytes.size()));
    put(Function+0x2c,code);
    std::memcpy(image+code,bytes.data(),bytes.size());
}
RngSite locate(Addr cursor,Addr second=0,bool direct=true){
    put(Opcode,cursor);put(Opcode+4,second);
    RngSite site;
    rng_location(site,memory,Function,Opcode,direct);
    return site;
}
void offsets(){
    // The 0x30 in Push's data must not be counted as a third site.
    const std::vector<uint8_t> code={0x96,2,0,4,0x30,0x30,0x12,0x30,0};
    function(code);
    auto first=locate(Code+5),second=locate(Code+8);
    assert(first.have_code&&second.have_code&&first.code_hash==second.code_hash);
    assert(first.offset==5&&second.offset==7&&!first.unique&&!second.unique);
    assert(rng_site_fields(3,second).find(R"("offset_source":"cursor_candidate")")!=std::string::npos);
    assert(locate(Code+4).offset==UINT16_MAX);
    assert(locate(Code+6,Code+7).offset==UINT16_MAX);
    assert(locate(Code+6,Code+6).offset==5);
    assert(locate(0).offset==UINT16_MAX);
    function(code,Code+1000);
    auto moved=locate(Code+1005);
    assert(moved.offset==first.offset&&moved.code_hash==first.code_hash);
    function({0x30,0x3e,0});
    assert(locate(0).unique&&locate(0).offset==0);
    assert(locate(Code+1).unique&&locate(Code+1).offset==0);
    assert(locate(0,0,false).offset==UINT16_MAX);
    assert(locate(Code+1,0,false).offset==0);
    function({0x30,0x30,0});
    assert(locate(Code+1).offset==UINT16_MAX);
    function({0x30,0x96,3,0,0x30});
    assert(locate(Code+1).offset==UINT16_MAX);
    function({0x8e,0,0,0x30,0});
    assert(locate(Code+3).offset==UINT16_MAX);
    std::vector<uint8_t> long_code(255,0x12);
    long_code.insert(long_code.end(),{0x96,2,0,4,0x30,0x30,0});
    function(long_code);
    assert(locate(0).offset==260);
    put(Function+0x2c,UINT32_MAX-1);
    assert(!locate(0).have_code);
    put(Function+0x2c,0x2ffffu);
    assert(!locate(0).have_code);
    put(Function+0x18,Object);
    assert(!locate(0).have_code);
}

void receivers(){
    receiver(A,Clip,11);receiver(B,Clip,12);receiver(Root,Scene,99);
    std::atomic<uint64_t> ids{51};IdentityCache actors;
    for(Addr actor:{A,B}){
        auto* life=actors.observe(actor,actor==A?11:12,ids,true,true);
        assert(life);life->actor_tick=49;
    }
    auto observe=[&](Addr actor,uint64_t tick=50){
        RngSite site;
        const auto o=rng_receiver(memory,VM,actor+0x108);
        rng_attribute(site,memory,o,Root,99,actors.find(o),tick,Active);
        return site;
    };
    // Same tick, timestamp, active function and absent parent. The join
    // uses the operation ID even for a zero-draw call with bound 1.
    function({0x96,2,0,4,1,0x30,0x3e,0});
    RngRecord calls[3];
    for(unsigned i=0;i<3;++i){
        auto& row=calls[i];row.kind=RngKind::RandomN;
        row.context=3;row.tick=50;row.qpc=100;row.call_id=1001+i;
        row.data[8]=i==1?1:7;row.data[9]=i==1?0:1;
        row.data[6]=i==1?0:4;row.data[15]=Function;
    }
    auto original=calls[1];
    std::string rows[3];
    for(unsigned i=0;i<3;++i){
        const auto& row=calls[i];
        auto site=observe(i==1?B:A,row.tick);
        std::strcpy(site.function,"f_roll");
        rng_location(site,memory,row.data[15],0,true);
        assert(site.offset==5&&site.uid==(i==1?52:51));
        rows[i]=rng_site_fields(row.call_id,site);
        assert(rows[i].find(R"("attribution":"actor")")!=std::string::npos);
    }
    assert(rows[0].find(R"("rng_call_id":1001)")!=std::string::npos);
    assert(rows[1].find(R"("rng_call_id":1002)")!=std::string::npos);
    assert(rows[2].find(R"("rng_call_id":1003)")!=std::string::npos);
    assert(!std::memcmp(&original,&calls[1],sizeof(original)));
    assert(calls[0].data[9]+calls[1].data[9]+calls[2].data[9]==2);
    assert(observe(Root).global&&!observe(Root).uid);
    assert(rng_site_fields(1,observe(Root)).find(R"("attribution":"global","uid":null)")!=std::string::npos);
    put(Root+0xe8,100u);
    assert(!observe(Root).global);
    assert(!observe(A,51).uid&&!observe(A,48).uid);
    put(A+0x200,Cell{0,Bool,0});
    assert(!observe(A).uid);
    put(A+0x200,Cell{0,Bool,1});put(A+0xe8,13u);
    assert(!observe(A).uid);
    put(B+0x104,VM+8);
    assert(!observe(B).uid);
    assert(!rng_receiver(memory,VM,0)&&!rng_receiver(memory,VM,UINT32_MAX));
    assert(rng_site_fields(4,observe(B))==R"(,"rng_call_id":4,"function":null,"code_hash":null,"offset":null,"offset_source":null,"attribution":"unknown","uid":null)");
}
}
int main(){offsets();receivers();}
