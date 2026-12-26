#include "../src/movement.hpp"
#include "../src/captured.hpp"
#include "../src/identity_cache.hpp"
#include <cassert>
#include <type_traits>

using namespace ct;
static_assert(std::is_trivial<MovementReport>::value);
static_assert(sizeof(MovementReport)<=24*sizeof(Captured));

// Drive the real entry/return observer with a small, synthetic VM surface.
namespace {
constexpr unsigned TraceDepth=64,active_key=0,x_key=1,y_key=2,world_keys[]={0,0,0,0,0,0,3};
constexpr Addr Actor=0x10000,Args=0x20000,Speed=0x21000,Result=0x22000;
struct Dispatch {unsigned name,argc;Addr arg,actor;};
struct Tables {
    MovementTrace movement;
    IdentityCache identities;
    unsigned depth=1;
    Dispatch dispatch[TraceDepth]{};
    uint8_t evidence[64]{};
};
struct Context {Tables* tables;bool game=true;uint64_t tick=11;uint16_t names[4]={0,1,2,3};};
bool scoped=true;
uint32_t cookie=7;
float x=100,y=-30.5f,body=-5;
RawValue speed{},returned{};
RawValue number(float n){
    RawValue v{0,Float,0,0};
    std::memcpy(&v.payload,&n,4);
    return v;
}
static bool read(Addr a,uint32_t& out){
    if(a==Actor+0xe8){out=cookie;return true;}
    if(a==Args+4){out=Speed;return true;}
    return false;
}
static bool read(Addr a,RawValue& out){
    if(a==Speed){out=speed;return true;}
    if(a==Result){out=returned;return true;}
    return false;
}
static bool frame_for(Context*){return scoped;}
static Addr health_arg(const Dispatch& d,unsigned i){return i<d.argc?d.actor:0;}
static Value direct_value(Addr o,uint16_t field){
    if(o!=Actor)return {};
    if(field==active_key)return {0,Bool,1,ReadStatus::Ok};
    return from_raw(number(field==x_key?x:field==y_key?y:body));
}
#include "../src/movement_observer.inc"

Tables t;
Context c{&t};
static void request(const char* name,float delta){
    t.dispatch[t.depth-1]={0,2,Args,Actor};
    speed=number(delta);
    assert(begin_movement(c,movement_method(name)));
    speed=number(999); // Argument temporaries can be overwritten before return.
}
static void finish(uint8_t code,bool ok){
    returned={0,Bool,0,uint32_t(ok)};
    end_movement(c,code,reinterpret_cast<void*>(uintptr_t(Result)));
}
static std::string encode(){
    std::string json;
    append_movement_trace(json,t.movement.report);
    return json;
}
static void diagonal_edge(Identity& life){
    for(unsigned tick=11;tick<=13;++tick){
        t.movement.begin();c.tick=tick;life.actor_tick=tick-1;
        request("f_MoveCharH",2);
        x+=2;finish(MoveH,true);
        request("f_MoveCharV",tick==13?2:-2);
        if(tick==11)y=-31;
        if(tick==13)y+=2;
        finish(MoveV,tick!=12);
        const auto& h=t.movement.report.rows[0];
        const auto& v=t.movement.report.rows[1];
        assert(t.movement.report.used==2&&h.uid==1&&v.uid==1);
        assert(h.end.x==h.start.x+2&&h.end.y==h.start.y&&v.start.x==h.end.x);
        assert(v.start.y==h.end.y&&v.start.body_y==-5&&v.end.body_y==-5);
        assert(v.end.y-v.start.y==(tick==11?-0.5:tick==12?0:2));
        if(tick==11)assert(encode().find(R"({"ordinal":2,"uid":1,"axis":"y","start_x":102,"start_y":-30.5,"dx":0,"dy":-2,"end_x":102,"end_y":-31,"body_y_before":-5,"body_y_after":-5,"returned":true,"cause":"unknown"})")!=std::string::npos);
        if(tick==12)assert(encode().find(R"("dy":-2,"end_x":104,"end_y":-31)")!=std::string::npos);
        if(tick==13)assert(encode().find(R"("dy":2,"end_x":106,"end_y":-29)")!=std::string::npos);
    }
}
static void nested_checks(){
    t.movement.begin();
    request("f_MoveCharH",3);
    ++t.depth;
    request("f_MoveCharV",-1.0f/256);
    ++t.depth;
    t.dispatch[2]={0,2,Args,Actor+1};
    assert(!begin_movement(c,WallV));
    t.dispatch[2].actor=Actor;
    assert(!begin_movement(c,WallH)&&begin_movement(c,WallV));
    finish(WallV,true);
    --t.depth;finish(MoveV,false);
    assert(t.movement.current==1);
    assert(begin_movement(c,ScreenX));finish(ScreenX,false);
    t.dispatch[1]={1,2,Args,Actor};
    t.evidence[1]=movement_method("f_PlainMCH");
    ++t.depth;
    assert(begin_movement(c,BspIndex));
    returned={0,Int,0,0};
    end_movement(c,BspIndex,reinterpret_cast<void*>(uintptr_t(Result)));
    t.depth=1;finish(MoveH,true);
    auto text=encode();
    assert(text.find(R"("on_screen":false,"bsp_hit_index":0,"cause":"unknown")")!=std::string::npos);
    assert(text.find(R"("ordinal":2,"parent_ordinal":1,"uid":1)")!=std::string::npos);
    assert(text.find(R"("dy":-0.00390625)")!=std::string::npos);
    assert(text.find(R"("returned":false,"hit_wall":true,"cause":"wall")")!=std::string::npos);
    movement_index(t.movement.report.rows[0],from_raw(number(1)));
    assert(encode().find("bsp_hit_index")==std::string::npos);
}
static void missing_or_reused(Identity& life){
    t.movement.begin();scoped=false;
    assert(!begin_movement(c,MoveH));scoped=true;
    c.game=false;assert(!begin_movement(c,MoveV));c.game=true;
    assert(!movement_method("f_Walk")&&!movement_method("f_MoveKidV"));
    request("f_MoveCharH",INFINITY);
    ++cookie;finish(MoveH,true);--cookie;
    assert(encode().find(R"("dx":null,"dy":0,"end_x":null,"end_y":null)")!=std::string::npos);
    request("f_MoveCharV",0);
    ++life.uid;finish(MoveV,true);
    assert(std::isnan(t.movement.report.rows[1].end.y));
    life.actor_tick=c.tick-2;
    request("f_MoveCharH",1);finish(MoveH,true);
    assert(!t.movement.report.rows[2].uid);
    request("f_MoveCharV",1);t.movement.begin();finish(MoveV,true);
    assert(encode()==R"(,"moves":[],"trace_truncated":false,"trace_omitted":0)");
}
static void over_limit(){
    for(unsigned i=0;i<MovementLimit+2;++i){
        t.dispatch[0]={0,2,Args,Actor};
        if(begin_movement(c,MoveH))finish(MoveH,true);
    }
    t.depth=TraceDepth+1;assert(!begin_movement(c,MoveV));t.depth=1;
    assert(t.movement.report.used==MovementLimit);
    assert(encode().find(R"("trace_truncated":true,"trace_omitted":3)")!=std::string::npos);
}
}
int main(){
    std::atomic<uint64_t> next{1};
    auto* life=t.identities.observe(Actor,cookie,next,true,true);
    assert(life);
    diagonal_edge(*life);
    nested_checks();
    missing_or_reused(*life);
    over_limit();
}
