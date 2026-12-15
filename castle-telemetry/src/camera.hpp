#pragma once
#include "core.hpp"
#include <cmath>
namespace ct {
inline constexpr const char* CameraFields[]={"camera_x","camera_y","left","right","top","bottom","scale","scale_mod","rot","GAME_WIDTH","GAME_HEIGHT","compensated_camera_y","SCREEN_WIDTH","SCREEN_HEIGHT","ride_rotation","GAME_SCALE","shake","shake_intensity"};
inline constexpr unsigned CameraFieldCount=sizeof(CameraFields)/sizeof(CameraFields[0]);
inline constexpr bool camera_on_main(unsigned i){return i<9 || i>=16;}
inline bool camera_number(Value v,double& out) {
    if(v.status!=ReadStatus::Ok)return false;
    if(v.type==Int)out=int32_t(v.bits);
    else if(v.type==Float){float x;std::memcpy(&x,&v.bits,4);out=x;}
    else return false;
    return std::isfinite(out);
}
inline bool camera_bounds(const Value* v) {
    double left,right,top,bottom;
    return camera_number(v[2],left)&&camera_number(v[3],right)&&camera_number(v[4],top)&&camera_number(v[5],bottom)&&left<right&&top<bottom;
}
}
