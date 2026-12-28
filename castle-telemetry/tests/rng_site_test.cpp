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

void actor_arguments(){
    receiver(A,Clip,11);receiver(B,Clip,12);receiver(Root,Scene,99);
    std::atomic<uint64_t> ids{51};IdentityCache actors;
    actors.observe(A,11,ids,true,true)->actor_tick=49;
    actors.observe(B,12,ids,true,true)->actor_tick=50;
    constexpr Addr Args=0x1a000,Temps=0x1b000;
    auto argument=[](unsigned i,Addr actor){
        put(Args+i*4,Temps+i*16);
        put(Temps+i*16,RawValue{actor,actor?Clip:Int,0,0});
    };
    auto enter=[&](Addr actor,unsigned depth=0,unsigned count=1){
        put(VM+0x2ea4,depth);argument(0,actor);
        RngInvocation call;
        rng_snapshot_args(call,memory,actors,VM,50,Active,Args,count);
        return call;
    };
    auto roll=[&](const RngInvocation& call,unsigned depth=1,uint64_t tick=50,bool frame=false){
        put(VM+0x2ea4,depth);
        RngSite site;
        rng_attribute(site,memory,Root,Root,99,nullptr,tick,Active);
        rng_attach_args(site,call,memory,actors,VM,tick,Active,frame);
        assert(site.global&&!site.uid);
        return site;
    };
    auto first=enter(A);
    // Reuse a populated dispatch slot. Failed reads must not look like a
    // successful scan of scalar arguments or retain the previous actor.
    auto unreadable=first;
    for(Addr vector:{Addr(0),Addr(sizeof(image)),Args}){
        put(Args,Addr(sizeof(image)));
        rng_snapshot_args(unreadable,memory,actors,VM,50,Active,vector,1);
        auto site=roll(unreadable);
        assert(site.arg_status==ArgStatus::SnapshotMissing&&!site.actor_args[0]);
    }
    put(VM+0x2ea4,0u);
    argument(1,B);
    rng_snapshot_args(unreadable,memory,actors,VM,50,Active,Args,2);
    assert(!roll(unreadable).actor_args[0]&&roll(unreadable).actor_args[1]==52);
    auto nested=enter(0,1);
    assert(!roll(nested,2).actor_args[0]&&roll(nested,2).arg_status==ArgStatus::NoActor);
    assert(roll(first,2).arg_status==ArgStatus::DepthMismatch&&!roll(first,2).actor_args[0]);
    assert(roll(first,1,51).arg_status==ArgStatus::SnapshotMissing);
    const auto miss=rng_site_fields(1,roll(first,2));
    assert(miss.find(R"("actor_arg_status":"depth_mismatch")")!=std::string::npos);
    assert(miss.find(R"("actor_arg_entry_depth":0,"actor_arg_site_depth":2)")!=std::string::npos);
    // Profiled opcode data starts at EBP-16. Only the current interpreter
    // frame can corroborate an invocation with a different depth delta.
    const Addr state=Root+0x108;
    put(Opcode+12,state);put(Opcode+24,0x12340008u);put(Opcode+28,1u);put(Opcode+32,Args);
    auto matches=[&]{return rng_dispatch_frame(memory,Opcode,state,8,1,Args);};
    assert(matches());
    assert(!rng_dispatch_frame(memory,Opcode,state,9,1,Args));
    assert(!rng_dispatch_frame(memory,Opcode,state,8,2,Args));
    assert(!rng_dispatch_frame(memory,Opcode,state+1,8,1,Args));
    assert(!rng_dispatch_frame(memory,UINT32_MAX-12,state,8,1,Args));
    for(auto depth:{0u,1u,2u}){
        const auto site=roll(first,depth,50,matches());
        assert(site.actor_args[0]==51&&site.arg_status==ArgStatus::Verified&&site.arg_proof==ArgProof::Frame);
    }
    put(Opcode+32,Args+4);
    assert(!matches()&&!roll(first,2,50,matches()).actor_args[0]);
    auto second=enter(B); // Reuses the first call's temporary.
    const auto row=rng_site_fields(10,roll(first));
    assert(row.find(R"("attribution":"global","uid":null,"actor_args":[{"index":0,"uid":51}])")!=std::string::npos);
    assert(roll(second).actor_args[0]==52);
    assert(!roll(first,1,51).actor_args[0]);
    argument(1,0);argument(2,B);argument(RngArgLimit,B);
    auto both=enter(A,0,RngArgLimit+1);
    const auto pair=rng_site_fields(11,roll(both));
    assert(pair.find(R"("actor_args":[{"index":0,"uid":51},{"index":2,"uid":52}])")!=std::string::npos);
    put(A+0x200,Cell{0,Bool,0});
    assert(!roll(first).actor_args[0]);
    auto inactive=enter(A);
    put(A+0x200,Cell{0,Bool,1});
    assert(!roll(inactive).actor_args[0]);
    assert(roll(inactive).arg_status==ArgStatus::SnapshotRejected);
    // The actor belongs to a loaded movie. Its own context differs from
    // the global helper's. The same actor is tracked by the gameplay VM.
    put(A+0x104,VM+8);put(A+0x108,VM+8);
    put(B+0x104,VM+16);put(B+0x108,VM+16);
    auto external_a=enter(A),external_b=enter(B);
    assert(!rng_receiver(memory,VM,A+0x108));
    assert(roll(external_a).actor_args[0]==51&&roll(external_b).actor_args[0]==52);
    assert(roll(external_a).arg_proof==ArgProof::Depth);
    put(Temps,RawValue{A,Object,0,0});
    RngInvocation generic;
    rng_snapshot_args(generic,memory,actors,VM,50,Active,Args,1);
    assert(roll(generic,2).actor_args[0]==51);
    put(A+0x18,Array);assert(!roll(external_a).actor_args[0]);
    put(A+0x18,Clip);put(A+0xe8,13u);
    assert(roll(external_a).arg_status==ArgStatus::ActorChanged);
    assert(roll(both).arg_status==ArgStatus::Partial);
    assert(roll(both).candidates==5&&roll(both).snapshots==5);
    assert(!roll(first).actor_args[0]&&roll(both).actor_args[2]==52);
    actors.observe(B,12,ids,true,false);
    actors.observe(B,12,ids,true,true)->actor_tick=50;
    assert(!roll(second).actor_args[0]); // Recycled life, unchanged allocation.
    assert(rng_site_fields(12,roll(both)).find("actor_args")==std::string::npos);
    assert(!roll(enter(B,31),32).actor_args[0]);
}
}
int main(){offsets();receivers();actor_arguments();}
