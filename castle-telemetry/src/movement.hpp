#pragma once
#include "camera.hpp"
#include <cstdio>
#include <string>

namespace ct {
enum MovementMethod:uint8_t {
    MoveH=32,MoveV,WallH,WallV,ScreenX,ScreenY,SafeX,SafeY,BspIndex,GroundH,GroundV
};
inline uint8_t movement_method(const char* name){
    if(!std::strcmp(name,"f_MoveCharH"))return MoveH;
    if(!std::strcmp(name,"f_MoveCharV"))return MoveV;
    if(!std::strcmp(name,"f_HitWallH"))return WallH;
    if(!std::strcmp(name,"f_HitWallV"))return WallV;
    if(!std::strcmp(name,"f_SZ_PlayerXOnScreen"))return ScreenX;
    if(!std::strcmp(name,"f_SZ_PlayerYOnScreen"))return ScreenY;
    if(!std::strcmp(name,"f_SZ_PlayerWithinSafeScreen"))return SafeX;
    if(!std::strcmp(name,"f_SZ_PlayerYDiffMax"))return SafeY;
    if(!std::strcmp(name,"f_BSPCheckLastHitIndex"))return BspIndex;
    if(!std::strcmp(name,"f_PlainMCH"))return GroundH;
    if(!std::strcmp(name,"f_PlainMCV"))return GroundV;
    return 0;
}

// One detached page per context and tick. Reserve at entry, so a recursive
// call can return first without changing the order of the requests.
constexpr unsigned MovementLimit=32;
enum class MoveTest:uint8_t {Missing,False,True,Ambiguous};
struct MovementPosition {double x,y,body_y;};
struct MovementRow {
    uint64_t uid;
    MovementPosition start,end;
    double speed;
    int32_t bsp_index;
    uint8_t parent;
    bool horizontal;
    MoveTest returned,wall,on_screen,screen_limit;
};
struct MovementReport {
    unsigned used,omitted;
    MovementRow rows[MovementLimit];
};
inline double movement_number(Value v){
    double n=0;
    return camera_number(v,n)?n:NAN;
}
inline MoveTest movement_bool(Value v){
    if(v.status!=ReadStatus::Ok||v.type!=Bool)return MoveTest::Missing;
    return (v.bits&255)?MoveTest::True:MoveTest::False;
}
inline void movement_check(MoveTest& check,Value v){
    // A second call is ambiguous, even when the first result was unreadable.
    const auto answer=movement_bool(v);
    check=check==MoveTest::Missing&&answer!=MoveTest::Missing?answer:MoveTest::Ambiguous;
}
inline void movement_index(MovementRow& row,Value v){
    const auto n=movement_number(v);
    if(!(n>=0&&n<=INT32_MAX)||n!=int32_t(n)||(row.bsp_index!=-1&&row.bsp_index!=int32_t(n)))
        row.bsp_index=-2;
    else row.bsp_index=int32_t(n);
}

// Only the VM thread sees these addresses. Revalidate both the allocation
// and the script life before accepting any observations from the return.
struct MovementScope {
    Addr actor;
    uint32_t cookie;
    unsigned depth;
};
struct MovementTrace {
    MovementReport report{};
    MovementScope pending[MovementLimit]{};
    uint8_t current=0;
    void begin(){current=0;report.used=report.omitted=0;}
    void omit(){if(report.omitted<UINT32_MAX)++report.omitted;}
    MovementRow* enter(bool horizontal,unsigned depth){
        if(report.used>=MovementLimit){omit();return nullptr;}
        pending[report.used]={0,0,depth};
        auto& row=report.rows[report.used++];
        row={0,{NAN,NAN,NAN},{NAN,NAN,NAN},NAN,-1,current,horizontal,
             MoveTest::Missing,MoveTest::Missing,MoveTest::Missing,MoveTest::Missing};
        current=uint8_t(report.used);
        return &row;
    }
    MovementRow& row(){return report.rows[current-1];}
    MovementScope& scope(){return pending[current-1];}
    void leave(){current=row().parent;}
};
inline uint64_t movement_uid(const Identity* life,Addr actor,uint32_t cookie,uint64_t tick){
    if(!life||life->object!=actor||life->cookie!=cookie||!life->actor_tick||
       tick<life->actor_tick||tick-life->actor_tick>1||!life->active_known||!life->active)return 0;
    return life->uid;
}
inline void append_movement_trace(std::string& json,const MovementReport& report){
    auto number=[](double n)->std::string{
        if(!std::isfinite(n))return "null";
        char buf[40];std::snprintf(buf,sizeof(buf),"%.17g",n);return buf;
    };
    auto answer=[](MoveTest test){
        return test==MoveTest::True?"true":test==MoveTest::False?"false":"null";
    };
    json+=",\"moves\":[";
    for(unsigned i=0;i<report.used;++i){
        const auto& row=report.rows[i];
        if(i)json+=',';
        json+="{\"ordinal\":"+std::to_string(i+1);
        if(row.parent)json+=",\"parent_ordinal\":"+std::to_string(row.parent);
        json+=",\"uid\":"+(row.uid?std::to_string(row.uid):"null");
        json+=row.horizontal?",\"axis\":\"x\"":",\"axis\":\"y\"";
        json+=",\"start_x\":"+number(row.start.x)+",\"start_y\":"+number(row.start.y)
            +",\"dx\":"+number(row.horizontal?row.speed:0)+",\"dy\":"+number(row.horizontal?0:row.speed)
            +",\"end_x\":"+number(row.end.x)+",\"end_y\":"+number(row.end.y)
            +",\"body_y_before\":"+number(row.start.body_y)+",\"body_y_after\":"+number(row.end.body_y)
            +",\"returned\":"+answer(row.returned);
        if(row.wall!=MoveTest::Missing)json+=std::string(",\"hit_wall\":")+answer(row.wall);
        if(row.on_screen!=MoveTest::Missing)json+=std::string(",\"on_screen\":")+answer(row.on_screen);
        if(row.screen_limit!=MoveTest::Missing){
            json+=row.horizontal?",\"within_safe_screen\":":",\"y_diff_max\":";
            json+=answer(row.screen_limit);
        }
        if(row.bsp_index>=0)json+=",\"bsp_hit_index\":"+std::to_string(row.bsp_index);
        json+=row.wall==MoveTest::True&&row.returned==MoveTest::False?
            ",\"cause\":\"wall\"}":",\"cause\":\"unknown\"}";
    }
    json+="],\"trace_truncated\":";
    json+=report.omitted?"true":"false";
    json+=",\"trace_omitted\":"+std::to_string(report.omitted);
}
}
