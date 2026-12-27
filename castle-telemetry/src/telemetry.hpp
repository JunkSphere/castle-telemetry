#pragma once
#include <windows.h>
#include "captured.hpp"
#include "player_ping.hpp"
#include "ordered_inputs.hpp"
#include "movement.hpp"
#include "clip_trace.hpp"
#include "projectile_contacts.hpp"
#include "rng_site.hpp"
#include "health_events.hpp"
#include "native_text.hpp"
#include "hit_state.hpp"
#include "camera.hpp"
#include "attributes.hpp"
#include "scene.hpp"
#include "world.hpp"
#include "within_tick.hpp"
#include "display_tree.hpp"
namespace ct {
static_assert(std::atomic<uint64_t>::is_always_lock_free,"Callback counters require lock-free x86 atomics");
constexpr unsigned MaxProps=24,MaxArgs=12,MaxPlayers=16,MaxEnemies=512,MaxWanted=800,InlineContexts=64;
enum class Kind:uint32_t {Context=1,TickBegin,TickEnd,Entity,CallEnter,CallExit,Identity,Property,Diagnostic,SceneState,CameraState,Appearance,InputMapping,InputState,KeyQueries,AttributeName,DisplayPage,AttributePage,Writes,ScreenPage,VmPage,VmFields,VmAssignment,VmSummary,VmArgs,DisplayText,AttackPage,VisualPage,DropOrigin,PlayerName,Sound,Movement,RngSite,ProjectileContact,ClipTrace};
struct Event {
    Kind kind=Kind::Diagnostic;
    uint32_t context=0,thread=0,flags=0,object=0,cookie=0,index=0,count=0;
    uint64_t tick=0,qpc=0,uid=0,call=0,parent_call=0,aux=0;
    uint64_t scene_id=0;
    Location location=Location::Unknown;
    SceneReason scene_reason=SceneReason::InvalidContext;
    SceneStatus scene_status=SceneStatus::Unknown;
    char name[64]{};
    DisplayState display;
    uint16_t walk_rank=0;bool reset=false,measured=false,critical=false;
    int32_t shown=0;
    Motion pose;
    HitState hit;
    BodyParts parts;
    WeaponTrace weapons{};
    PlayerPing ping{};
    HealthEvent health{};
    union {
        Captured values[MaxProps>CameraFieldCount?MaxProps:CameraFieldCount];
        QueryReport queries;
        MovementReport movement;
        ClipPage clips;
        RngSite rng_site;
        ProjectileContact contact;
        DrawNode draw[DrawPage];
        DisplaySample display_text;
        PropertyWrite writes[WritesPerPage];
        AttrItem fields[AttrPerPage];
        char intern[AttrTextSize];
    };
    static_assert(sizeof(QueryReport)<=sizeof(values),"ordered queries must fit in the existing event");
    static_assert(sizeof(ClipPage)<=sizeof(values));
    static_assert(sizeof(MovementReport)<=sizeof(values),"movement trace must fit in the existing event");
    static_assert(sizeof(RngSite)<=sizeof(values),"RNG site must fit in the existing event");
    static_assert(sizeof(ProjectileContact)<=sizeof(values));
    Event():values{}{}

};
struct Config {
    static constexpr unsigned DefaultSnapshotBudgetUs=4000;
    char props[MaxProps][64]{};unsigned prop_count=0;
    char traces[16][64]{};unsigned trace_count=0;
    char path[8][64]{};unsigned path_count=0;
    unsigned max_enemies=256,max_players=10,name_batch=256,call_budget=128,snapshot_budget_us=DefaultSnapshotBudgetUs;
    AttrConfig attributes;
    bool player_names=true,sounds=true;
    bool intra_tick=true,paranoid=false,screens=true,hitboxes=true,demo=false,compact_timing=false;
    unsigned flush_ms=500;
    bool role_evidence=true,combat=true,scenery=true;
    bool weapon_calls=true,motion=true,enemy_parts=true,unnamed_frames=true,animals=true,drops=true,projectiles=true;
    unsigned effects=EffectBits;
    bool auxiliary_ticks=false;
    unsigned world_budget_us=0,placement_budget_us=0;
    bool diagnostic_properties=false,trace_all=false,diagnostic_only=false,rng_enabled=true;
    unsigned clip_player=0,clip_enemy=0;
    bool clip_trace=false;
    bool ordered_inputs=false,movement_trace=false,rng_sites=false,projectile_contacts=false;
};
extern HMODULE self_module;
extern const char* startup_origin;
extern Config config;
// The independent resistance channel belongs to players, allies and enemies.
// Preserve full discovery on world objects when enabled, but avoid scanning
// or writing empty attribute pages for every pickup and projectile in Demo.
inline bool capture_attributes(uint32_t flags) {
    if(flags&EffectBits)return false;
    if(flags&(AnimalBit|DropBit|ProjectileBit))return config.attributes.enabled;
    return config.attributes.collect();
}
extern std::atomic<bool> enabled,stop_requested;
extern std::atomic<uint32_t> drops,read_faults,thread_skips,context_overflow,context_unready,placement_timeouts,unscoped_advances,active_hooks;
extern std::atomic<uint64_t> auxiliary_skipped;
extern uint64_t qpc_frequency;
uint64_t qpc();
bool publish(const Event& e);
void read_config(const wchar_t* ini);
bool install_hooks(uintptr_t base,char* error,size_t error_size);
void startup_checkpoint(const char* stage,uint32_t detail=0);
DWORD WINAPI worker(void*);
}
extern "C" int ct_safe_read(uint32_t,void*,size_t);
extern "C" int ct_safe_string(uint32_t,char*,unsigned);
