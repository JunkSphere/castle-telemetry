// Exercise the production projectile observer against synthetic VM dictionaries.
// No game installation, scripted assets or hitbox inference are required.
#include "../src/projectile_contacts.hpp"
#include "../src/movement.hpp"
#include "../src/world.hpp"
#include <atomic>
#include <cassert>
#include <vector>
using namespace ct;
namespace {
constexpr unsigned TraceDepth=6,Pool=MaxAnimals+1;
constexpr Addr Shot=0x10000,Body=0x11000,Shadow=0x12000,A=0x13000,B=0x14000,
    Zone=0x15000,Input=0x16000,Args=0x17000;
constexpr uint16_t x_key=0,y_key=1,height_key=10,zone_key=30,width_key=31,
    stop_key=32,damage_key=33,Victim=35;
uint16_t hit_keys[10]={0,0,0,0,0,0,0,0,0,Victim-1},world_keys[WorldKeyCount];
struct Dispatch {uint16_t name,argc;Addr arg,receiver;};
struct Tables {
    WorldLife lives[Pool+1]{};
    unsigned depth=2;
    Dispatch dispatch[TraceDepth]{};
    ProjectileCheck contacts[TraceDepth]{};
} t;
struct Context { Tables* tables=&t;bool game=true;uint64_t tick=5;uint16_t names[40]{}; } c;
struct Event {
    uint64_t call=0,qpc=0,parent_call=0;
    unsigned count=1;
    Value values[1]{{Shot,Clip,0,ReadStatus::Ok}};
    Motion pose{};
    ProjectileContact contact;
};
enum class Kind {ProjectileContact};
std::vector<Event> rows;
static Event event(Kind,Context*){return {};}
static void publish(const Event& e){rows.push_back(e);}
std::atomic<uint64_t> next_uid{50};
static uint64_t qpc(){static uint64_t now=1;return ++now;}
std::atomic<bool> enabled{true};
struct ObserveScope {~ObserveScope(){}};
unsigned char bytes[0x20000]{};
Memory memory{nullptr,[](void*,Addr a,void* d,size_t n){
    if(uint64_t(a)+n>sizeof(bytes))return false;
    std::memcpy(d,bytes+a,n);return true;
}};
template<class T>bool read(Addr a,T& v){return memory.read(a,v);}
template<class T>void put(Addr a,T v){assert(a+sizeof(T)<=sizeof(bytes));std::memcpy(bytes+a,&v,sizeof(v));}
void clip(Addr o,std::initializer_list<std::pair<uint16_t,Cell>> values){
    put(o+0x18,Clip);put(o+0xe8,o+1);put(o+4,uint32_t(values.size()));put(o+8,o+0x200);
    Addr entry=o+0x200,cell=o+0x500;
    for(auto& p:values){put(entry,Entry{p.first,0,cell});put(cell,p.second);entry+=8;cell+=12;}
}
static Value direct_value(Addr o,uint16_t k){
    Addr ptr=0;
    return o&&table_find(memory,o+4,k,ptr)==ReadStatus::Ok?cell_value(memory,ptr):Value{};
}
static unsigned health_pool(Context&,Addr o){return o==Shot?Pool:0;}
static uint64_t moving_actor(Context&,Addr o,uint32_t cookie){
    if(cookie!=o+1)return 0;
    return o==A?101:o==B?102:0;
}
static Addr health_arg(const Dispatch& d,unsigned){return d.arg;}
static bool name_at(Context&,uint16_t n,char* label,unsigned){
    std::strcpy(label,n==1?"stun":n==2?"blocked":n==3?"block1":"idle");return true;
}
bool reject=false;
static void original_set(void*,uint32_t,const RawValue*){
    RawValue v{};assert(read(Input,v));
    Addr cell=0;assert(table_find(memory,Shot+4,Victim,cell)==ReadStatus::Ok);
    if(!reject)put(cell,Cell{v.object,v.type,v.payload});
}
#include "../src/projectile_observer.inc"
void check(uint64_t call){
    t.depth=2;t.dispatch[1]={99,1,Shot,0};projectile_dispatch(c);
    Event e;e.call=call;e.qpc=qpc();e.pose.body.valid=true;e.pose.body.ty=-4;
    begin_projectile_check(c,e);
}
void victim(Addr who){
    put(Input,RawValue{who,who?Clip:Undefined,0,0});
    watch_projectile_victim(c,reinterpret_cast<void*>(Shot),Victim,reinterpret_cast<const RawValue*>(Input));
}
void stop(Addr who,unsigned label){
    put(Args,Input);put(Input,RawValue{0,String,0,label});
    ++t.depth;t.dispatch[t.depth-1]={c.names[stop_key],1,Args,who};
    projectile_dispatch(c);end_projectile_dispatch(c,false);--t.depth;
}
void handler(Addr shot=Shot){
    t.dispatch[1]={c.names[22],1,shot,shot};projectile_dispatch(c);
}
void end_parent(){t.depth=1;end_projectile_dispatch(c,false);t.depth=2;}
std::string json(){
    std::string text;append_projectile_contact(text,rows.back().parent_call,rows.back().contact);return text;
}
Cell I(int n){return {0,Int,uint32_t(n)};}
void setup(){
    for(unsigned i=0;i<40;++i)c.names[i]=i+1;
    for(unsigned i=0;i<WorldKeyCount;++i)world_keys[i]=i;
    clip(Shot,{{1,I(12)},{2,I(34)},{11,I(6)},{15,{Shadow,Object,0}},{16,I(1)},
               {17,I(7)},{18,I(0)},{Victim,{0,Undefined,0}}});
    clip(Body,{});clip(Shadow,{{6,I(1)}});put(Shot+0xc8,Body);
    put(Body+0xc4,Shot);put(Body+0xb2,c.names[12]);
    clip(Zone,{{1,I(15)},{32,I(8)}});
    for(Addr o:{A,B})clip(o,{{1,I(17)},{2,I(34)},{7,I(-3)},{11,I(25)},{31,{Zone,Object,0}}});
}
}
int main(){
    setup();
    // Both actors overlap. The two writes establish order, only the last
    // victim reaches the adjacent boomerang handler. No HP event is needed.
    check(7);victim(0);victim(B);victim(0);victim(A);end_projectile_dispatch(c,true);
    handler();stop(B,1);stop(A,1);end_projectile_dispatch(c,false);end_parent();
    assert(rows.size()==2&&rows[0].contact.ordinal==1&&rows[0].contact.target_uid==102);
    assert(rows[0].contact.evidence==ContactEvidence::Victim);
    assert(rows[1].contact.ordinal==2&&rows[1].contact.target_uid==101&&rows[1].parent_call==7);
    assert(rows[1].contact.projectile_uid==50&&rows[1].contact.target_w==8&&rows[1].contact.zone_x==15);
    assert(json().find(R"("projectile_body_y":-4,"projectile_h":6,"target_x":17,"target_y":34,"target_body_y":-3,"target_h":25)")!=std::string::npos);
    assert(json().find(R"("result":"stun")")!=std::string::npos);
    // No write means no target, even on true with a stale victim field.
    check(8);end_projectile_dispatch(c,false);check(9);end_projectile_dispatch(c,true);
    assert(rows.size()==4&&!rows[2].contact.target_uid&&!rows[3].contact.target_uid);
    assert(json().find(R"("target_uid":null)")!=std::string::npos);
    // Return trip, both block labels, an unrelated method and an expired parent.
    ++c.tick;check(10);victim(0);stop(A,2);victim(0);stop(B,3);end_projectile_dispatch(c,false);
    assert(rows[4].contact.evidence==ContactEvidence::Blocked&&rows[4].contact.projectile_uid==50);
    assert(rows[5].contact.evidence==ContactEvidence::Block1&&rows[5].contact.target_uid==102);
    check(11);victim(A);end_projectile_dispatch(c,true);handler(Body);stop(A,1);end_projectile_dispatch(c,false);
    assert(rows.back().contact.evidence==ContactEvidence::Victim);
    check(12);victim(B);end_projectile_dispatch(c,true);end_parent();handler();stop(B,1);
    assert(rows.back().contact.evidence==ContactEvidence::Victim);
    // A new checkout reuses the pool slot, even the same body and cookie.
    t.lives[Pool]={};check(13);victim(B);end_projectile_dispatch(c,true);handler();
    t.depth=3;t.dispatch[2]={c.names[damage_key],2,B,0};projectile_dispatch(c);
    end_projectile_dispatch(c,false);t.depth=2;end_projectile_dispatch(c,false);
    assert(rows.back().contact.evidence==ContactEvidence::DamageCall&&rows.back().contact.projectile_uid==51);
    check(14);reject=true;victim(A);reject=false;end_projectile_dispatch(c,true);
    assert(!rows.back().contact.target_uid);
    check(15);put(A+0xe8,99u);victim(A);end_projectile_dispatch(c,true);put(A+0xe8,A+1);
    assert(!rows.back().contact.target_uid);
    check(16);victim(B);end_projectile_dispatch(c,true);t.lives[Pool]={};handler();stop(B,1);
    assert(rows.back().contact.evidence==ContactEvidence::Victim);
    auto n=rows.size();check(17);
    for(unsigned i=0;i<ProjectileContactLimit+3;++i)victim(i%2?A:B);
    end_projectile_dispatch(c,true);
    assert(rows.size()==n+ProjectileContactLimit&&rows.back().contact.omitted==3);
    assert(json().find(R"("trace_omitted":3)")!=std::string::npos);
}
