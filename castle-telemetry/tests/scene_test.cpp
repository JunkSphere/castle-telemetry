#include "../src/scene.hpp"
#include <cassert>
#include <iostream>
using namespace ct;
int main() {
    assert(is_function_reference({0x10000,0x4000,0,ReadStatus::Ok}));
    assert(is_function_reference({0x10000,0x200,0,ReadStatus::Ok}));
    assert(!is_function_reference({0x10000,Clip,0,ReadStatus::Ok}));
    char name[64];assert(scene_asset_name("../mapsoulfly/mapsoulfly.swf",true,name,sizeof(name))&&!strcmp(name,"mapsoulfly"));
    assert(scene_asset_name("..\\level11\\level11.swf",true,name,sizeof(name))&&!strcmp(name,"level11"));
    assert(!scene_asset_name("../map/map.swf",false,name,sizeof(name))&&!name[0]);
    SceneEvidence e;e.names_ready=true;e.path_complete=true;e.loader_flag_known=true;
    e.loader_ready=true;e.function_known=true;e.path="../map/map.swf";
    assert(decide_scene(e).location==Location::Map);
    e.path="../mapsoulfly/mapsoulfly.swf";assert(decide_scene(e).location==Location::Map);
    e.path="..\\MAP_NEW\\MAP_NEW.SWF";assert(decide_scene(e).location==Location::Map);
    e.path="../custom_map/map.swf";assert(decide_scene(e).location==Location::Unknown);
    // A new target path can be visible while the previous level's world and
    // b_loaded=true remain. The loading function takes priority over both.
    e.path="../map/map.swf";e.loading_function=true;e.world_present=true;
    assert(decide_scene(e).location==Location::Loading);
    e.loading_function=false;e.function_known=false;
    assert(decide_scene(e).location==Location::Unknown);
    e.function_known=true;e.loader_ready=false;assert(decide_scene(e).location==Location::Loading);
    e.loader_ready=true;e.path="../my_mod/arena.swf";assert(decide_scene(e).location==Location::Level);
    e.world_present=false;assert(decide_scene(e).location==Location::Unknown);
    e.path="../lobby/lobby.swf";e.world_present=true;assert(decide_scene(e).location==Location::Other);
    e.path="../map/map.swf";e.path_complete=false;assert(decide_scene(e).location==Location::Unknown);
    e.path_complete=true;e.loader_flag_known=false;assert(decide_scene(e).location==Location::Unknown);
    e.loader_flag_known=true;e.names_ready=false;assert(decide_scene(e).location==Location::Unknown);
    e.loading_function=true;assert(decide_scene(e).location==Location::Loading);
    e.loading_function=false;e.names_ready=true;e.path="";assert(decide_scene(e).location==Location::Unknown);
    std::cout<<"PASS: map variants, path boundaries, loading precedence, stale target, missing evidence, custom world, menu, truncation\n";
}
