#include "../src/camera.hpp"
#include <cassert>
#include <limits>
int main(){
static_assert(ct::CameraFieldCount==18);
static_assert(ct::camera_on_main(8) && !ct::camera_on_main(9) && !ct::camera_on_main(15));
static_assert(ct::camera_on_main(16) && ct::camera_on_main(17));
ct::Value v[ct::CameraFieldCount]{};auto set=[&](int i,float f){v[i].type=ct::Float;v[i].status=ct::ReadStatus::Ok;std::memcpy(&v[i].bits,&f,4);};
assert(!ct::camera_bounds(v));set(2,-424);set(3,424);set(4,-480);set(5,0);assert(ct::camera_bounds(v));
set(2,424);assert(!ct::camera_bounds(v));set(2,-424);set(4,std::numeric_limits<float>::quiet_NaN());assert(!ct::camera_bounds(v));
set(4,-480);v[3].status=ct::ReadStatus::Missing;assert(!ct::camera_bounds(v));
}
