#pragma once
#include "core.hpp"

namespace ct {
// 0x200 is the interpreter definition; live fp_Main cells also use the
// callable reference object constructed at game RVA 0x11dff8 (tag 0x4000).
inline bool is_function_reference(const Value& v) {
    return v.status==ReadStatus::Ok&&v.object&&(v.type==0x200||v.type==0x4000);
}
enum class Location:uint32_t {Unknown=0,Map,Level,Loading,Other};
enum class SceneStatus:uint32_t {Unknown=0,Loading,Loaded};
inline const char* scene_status_name(SceneStatus s){return s==SceneStatus::Loading?"loading":s==SceneStatus::Loaded?"loaded":"unknown";}
inline bool scene_asset_name(const char* path,bool complete,char* out,size_t capacity) {
    if(!capacity)return false;out[0]=0;if(!complete||!path)return false;
    const char* start=path;for(const char* p=path;*p;++p)if(*p=='/'||*p=='\\')start=p+1;
    size_t n=std::strlen(start);const char* dot=std::strrchr(start,'.');if(dot)n=size_t(dot-start);
    if(!n||n>=capacity)return false;std::memcpy(out,start,n);out[n]=0;return true;
}
enum class SceneReason:uint32_t {Indexing=0,LoadFunction,LoaderNotReady,PathUnavailable,
    LoaderFlagUnavailable,FunctionUnavailable,MapAsset,GameplayWorld,MenuAsset,WorldUnavailable,InvalidContext};
struct SceneEvidence {
    bool names_ready=false,path_complete=false,loader_flag_known=false,loader_ready=false;
    bool function_known=false,loading_function=false,world_present=false;
    const char* path="";
};
struct SceneDecision {Location location;SceneReason reason;};
inline char path_char(char c) {
    return c=='\\'?'/':(c>='A'&&c<='Z'?char(c-'A'+'a'):c);
}
// Match complete path components, never a substring such as "custom_map/map.swf".
inline bool asset_suffix(const char* path,const char* suffix) {
    size_t n=std::strlen(path),m=std::strlen(suffix);
    if(n<m || (n>m&&path_char(path[n-m-1])!='/'))return false;
    for(size_t i=0;i<m;++i)if(path_char(path[n-m+i])!=suffix[i])return false;
    return true;
}
inline SceneDecision decide_scene(const SceneEvidence& e) {
    if(e.function_known&&e.loading_function)return {Location::Loading,SceneReason::LoadFunction};
    if(e.loader_flag_known&&!e.loader_ready)return {Location::Loading,SceneReason::LoaderNotReady};
    if(!e.names_ready)return {Location::Unknown,SceneReason::Indexing};
    if(!e.path_complete||!e.path||!*e.path)return {Location::Unknown,SceneReason::PathUnavailable};
    if(!e.loader_flag_known)return {Location::Unknown,SceneReason::LoaderFlagUnavailable};
    // s_levelpath changes before the old asset is unloaded. A ready flag alone
    // cannot prove the destination is active: require a resolved function comparison.
    if(!e.function_known)return {Location::Unknown,SceneReason::FunctionUnavailable};
    if(asset_suffix(e.path,"map/map.swf")||asset_suffix(e.path,"map_new/map_new.swf")||asset_suffix(e.path,"mapsoulfly/mapsoulfly.swf"))
        return {Location::Map,SceneReason::MapAsset};
    if(asset_suffix(e.path,"lobby/lobby.swf")||asset_suffix(e.path,"pbp_editorinit/pbp_editorinit.swf"))
        return {Location::Other,SceneReason::MenuAsset};
    if(e.world_present)return {Location::Level,SceneReason::GameplayWorld};
    return {Location::Unknown,SceneReason::WorldUnavailable};
}
inline const char* location_name(Location location) {
    switch(location){case Location::Map:return "map";case Location::Level:return "level";
        case Location::Loading:return "loading";case Location::Other:return "other";default:return "unknown";}
}
inline const char* scene_reason_name(SceneReason reason) {
    switch(reason){
    case SceneReason::LoadFunction:return "load_function_active";
    case SceneReason::LoaderNotReady:return "loader_not_ready";
    case SceneReason::PathUnavailable:return "path_unavailable";
    case SceneReason::LoaderFlagUnavailable:return "loader_flag_unavailable";
    case SceneReason::FunctionUnavailable:return "loading_function_unresolved";
    case SceneReason::MapAsset:return "map_asset_loaded";
    case SceneReason::GameplayWorld:return "gameplay_world_loaded";
    case SceneReason::MenuAsset:return "menu_asset_loaded";
    case SceneReason::WorldUnavailable:return "world_unavailable";
    case SceneReason::InvalidContext:return "context_changed";
    default:return "name_indexing";
    }
}
}
