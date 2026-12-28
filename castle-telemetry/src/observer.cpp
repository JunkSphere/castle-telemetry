#include "telemetry.hpp"
#include "context_store.hpp"
#include "player_names.hpp"
#include <new>
#include "sound.hpp"
#include "identity_cache.hpp"
#include "shutdown.hpp"
#include "profile.hpp"
#include "rng.hpp"
#include "camera.hpp"
#include "inputs.hpp"
#include "../third_party/minhook/include/MinHook.h"
#include <intrin.h>
#include <cstdio>
#include <cstring>

namespace ct {
// All live reads happen on the thread that owns the relevant script context.
// The writer receives copies only. These structures never point into game-owned buffers for later use.
Config config;
std::atomic<uint64_t> auxiliary_skipped{0};
std::atomic<bool> enabled{false},stop_requested{false};
std::atomic<uint32_t> drops{0},read_faults{0},thread_skips{0},context_overflow{0},context_unready{0},placement_timeouts{0},unscoped_advances{0},active_hooks{0};
static uintptr_t image_base;
static std::atomic<uint64_t> next_uid{1},next_call{1};
static std::atomic<uint32_t> next_context{1};
struct Wanted {char name[64];uint32_t hash;};
static Wanted wanted[MaxWanted];static unsigned wanted_count;
static uint16_t wanted_hash[2048]; // index+1, zero means empty
static uint16_t text_key,ntext_key,zone_key,geyser_key,range_x_key,range_y_key,height_key,magic_type_key,human_key,friendly_key,main_menu_key;
static uint16_t pause_toggle_key,pause_select_key,pause_weapon_key,pause_weapon_bg_key;
static bool pause_keys_ready=false;
static uint16_t state_keys[4],walking_key,hp_key,attacker_key,owner_key,critical_key;
static uint16_t stock_key,uses_key,stats_key,pickup_key,player_ref_key;
static bool detailed_health(){return config.combat&&!config.demo;}
enum EvidenceCall:uint8_t {NoEvidence=0,Walk,Close,WalkInit,Death,Damage,Heal,ShowValue,NumericSetter,ManualPot,AutoPot,MusicFadeOut};
static_assert(uint8_t(MusicFadeOut)<uint8_t(MoveH),"Movement and other evidence use the same name cache");
static uint16_t prop_keys[MaxProps],path_keys[8],player_keys[MaxPlayers],enemy_keys[MaxEnemies];
static uint16_t laser_key,container_key,active_key,enemy_count_key,loader_key,enemy_slot_key;
static uint16_t map_key,main_key,level_path_key,level_id_key,loaded_key,main_function_key,load_function_key,main_state_key;
static PlayerKeys tag_keys;
static uint16_t insane_key;
static uint16_t hit_keys[HitCount],width_key,stop_key,damage_key;
static uint16_t shot_keys[ShotGateKeyCount];
static uint16_t camera_keys[CameraFieldCount],world_keys[WorldKeyCount],stat_keys[3];
static uint16_t appearance_keys[12],input_keys[20],meter_key,meter_target_key,boss_key,x_key,y_key;
// Keep large zero-filled tables in virtual storage instead of the PE payload.
// Keep only numeric dispatch keys on the hot path. Parent arguments are
// read while that dispatch is still on the stack. No game objects are retained.
constexpr unsigned TraceDepth=64,DropNames=12;
struct Dispatch{uint16_t name,argc;Addr arg,receiver;};
struct DropOrigin{
    uint64_t created=0,actor=0;
    uint32_t cookie=0;Addr object=0;
    uint16_t names[DropNames]{};
    uint8_t count=0;bool clipped=false;
    int32_t assigned_item=-1,assigned_weapon=-1;
};
struct AuditQueue {
    struct Ref{Addr obj;uint32_t type;};
    static constexpr unsigned Max=16384;
    Ref queue[Max];Addr seen[2*Max];
    unsigned used,issues;
    void reset(){used=issues=0;memset(seen,0,sizeof(seen));}
    void add(Addr obj,uint32_t type){
        if(obj<0x10000||obj>UINT32_MAX-0x140||(!is_clip(type)&&type!=Object&&type!=Array))return;
        unsigned i=((obj>>2)*2654435761u)>>(32-15);
        while(seen[i]&&seen[i]!=obj)i=(i+1)%(2*Max);
        if(seen[i])return;
        if(used==Max){issues|=AttributeCap;return;}
        seen[i]=obj;queue[used++]={obj,type};
    }
};
struct RuntimeTables {
    AttrScratch scratch{};
    AuditQueue audit{};
    unsigned depth=0;
    Dispatch dispatch[TraceDepth]{};
    RngInvocation rng_args[TraceDepth]{};
    PotionScope potions[TraceDepth]{};
    HealthEvent health[TraceDepth]{};
    DropOrigin origins[MaxEffects+1]{};
    uint8_t classification[65536]{};
    uint8_t evidence[65536]{};
    IdentityCache identities{};
    TickWrites writes{};
    uint8_t sent_names[8192]{};
    uint16_t pools[65536]{};
    FxStart effects[MaxEffects+1]{};
    WorldLife lives[1+MaxAnimals+MaxEffects]{};
    OrderedInputs ordered{};
    MovementTrace movement{};
    ClipTrace clips{};
    ProjectileCheck contacts[TraceDepth]{};
};

struct Context {
    Addr vm=0,root=0,table=0;uint32_t root_cookie=0,owner=0,id=0,names_done=1,names_count=0;
    uint16_t names[MaxWanted]{};
    RuntimeTables* tables=nullptr;
    uint64_t tick=0,parent_call=0,vm_order=0;
    uint32_t calls_this_tick=0,calls_skipped=0,diag_names=0;
    bool announced=false,game=false,menu=false,pause_screen=false;
    uint64_t scene_id=0,scene_serial=0;
    Location location=Location::Unknown;
    SceneReason scene_reason=SceneReason::InvalidContext;
    Captured scene_values[6]{};
    Addr scene_world=0;
    char scene_name[64]{};SceneStatus scene_status=SceneStatus::Unknown;
    InputBits input;
};
static ContextStore<Context,RuntimeTables,InlineContexts>::Block inline_tables[InlineContexts];
static ContextStore<Context,RuntimeTables,InlineContexts> contexts(inline_tables);
static std::atomic_flag registry=ATOMIC_FLAG_INIT;
static __declspec(thread) Context* last_context;
struct Frame {Frame* previous;Context* context;bool advanced;uint32_t advances;uint64_t start;bool boundary=false;};
static __declspec(thread) Frame* current_frame;
// Preserve the game's floating point environment, including x87, across observer work.
// The actual game calls run outside this scope and outside any exception recovery.
struct alignas(16) ObserveScope {
    unsigned char fx[512];DWORD last_error;
    ObserveScope(){_fxsave(fx);last_error=GetLastError();}
    ~ObserveScope(){SetLastError(last_error);_fxrstor(fx);}
};
struct HookCount {HookCount(){active_hooks.fetch_add(1);}~HookCount(){active_hooks.fetch_sub(1);}};
static bool copy_memory(void*,Addr a,void* d,size_t n) {
    if(ct_safe_read(a,d,n))return true;
    read_faults.fetch_add(1,std::memory_order_relaxed);return false;
}
static Memory memory{nullptr,copy_memory};
template<class T>static bool read(Addr a,T& v){return memory.read(a,v);}
static uint16_t add_wanted(const char* n) {
    for(unsigned i=0;i<wanted_count;++i)if(!strcmp(wanted[i].name,n))return uint16_t(i);
    if(wanted_count>=MaxWanted)return 0;
    auto k=wanted_count++;strncpy(wanted[k].name,n,63);wanted[k].hash=hash_name(n);
    unsigned h=wanted[k].hash&2047;while(wanted_hash[h])h=(h+1)&2047;wanted_hash[h]=uint16_t(k+1);return uint16_t(k);
}
static void prepare_names() {
    // Index zero is an ordinary lookup key here. Resolved VM name id zero means missing.
    for(unsigned i=0;i<config.prop_count;++i)prop_keys[i]=add_wanted(config.props[i]);
    for(unsigned i=0;i<config.path_count;++i)path_keys[i]=add_wanted(config.path[i]);
    char b[32];
    for(unsigned i=0;i<config.max_players;++i){snprintf(b,sizeof(b),"p%u",i+1);player_keys[i]=add_wanted(b);}
    for(unsigned i=0;i<config.max_enemies;++i){snprintf(b,sizeof(b),"e%u",i+1);enemy_keys[i]=add_wanted(b);}
    insane_key=add_wanted("insane_mode");
    if(config.player_names){
        for(unsigned i=0;i<HumanSlots;i++){
            snprintf(b,sizeof(b),"hud%u",i+1);tag_keys.hud[i]=add_wanted(b);
            snprintf(b,sizeof(b),"overlay%u",i+1);tag_keys.overlay[i]=add_wanted(b);
        }
        tag_keys.tag=add_wanted("gamertag");tag_keys.port=add_wanted("port");tag_keys.player=add_wanted("player_num");
        tag_keys.stats=add_wanted("stats");tag_keys.stuff=add_wanted("textstuff");tag_keys.select=add_wanted("selectscreen");
        tag_keys.local_get=add_wanted("GetLocalGamerTag");tag_keys.player_get=add_wanted("GetPlayerGamerTag");
    }
    if(config.projectile_contacts){
        width_key=add_wanted("w");stop_key=add_wanted("gotoAndStop");damage_key=add_wanted("f_Damage");
    }
    for(unsigned i=0;i<HitCount;++i)hit_keys[i]=add_wanted(HitFields[i]);
    for(unsigned i=0;i<ShotGateKeyCount;++i)shot_keys[i]=add_wanted(ShotGateKeys[i]);
    text_key=add_wanted("text");ntext_key=add_wanted("ntext");zone_key=add_wanted("zone");geyser_key=add_wanted("geyser");
    range_x_key=add_wanted("explosion_range_x");range_y_key=add_wanted("explosion_range_y");height_key=add_wanted("h");magic_type_key=add_wanted("magic_type");
    human_key=add_wanted("human");friendly_key=add_wanted("friendly_fire");main_menu_key=add_wanted("f_SetAnimalTimer");
    stat_keys[0]=add_wanted("resists");stat_keys[1]=add_wanted("combo_unlocks");stat_keys[2]=add_wanted("magic_unlocks");
    container_key=add_wanted("container");laser_key=add_wanted("laser");
    active_key=add_wanted("active");enemy_count_key=add_wanted("total_enemies");loader_key=add_wanted("loader");enemy_slot_key=add_wanted("e_pt");
    map_key=add_wanted("map");main_key=add_wanted("main");level_path_key=add_wanted("s_levelpath");level_id_key=add_wanted("level");
    loaded_key=add_wanted("b_loaded");main_function_key=add_wanted("fp_Main");
    load_function_key=add_wanted("f_LoadNewLevel");main_state_key=add_wanted("n_state");
    for(unsigned i=0;i<CameraFieldCount;++i)camera_keys[i]=add_wanted(CameraFields[i]);
    for(unsigned i=0;i<WorldKeyCount;++i)world_keys[i]=add_wanted(WorldNames[i]);
    state_keys[0]=add_wanted("wander");state_keys[1]=add_wanted("priority");
    state_keys[2]=add_wanted("temp_speed_x");state_keys[3]=add_wanted("temp_speed_y");
    walking_key=add_wanted("walking");hp_key=add_wanted("health");
    if(detailed_health()){
        stock_key=add_wanted("healthpots");uses_key=add_wanted("potionsUsed");stats_key=add_wanted("stats");
        pickup_key=add_wanted("pickup");player_ref_key=add_wanted("p_pt");
    }
    attacker_key=add_wanted("hitby");owner_key=add_wanted("owner");critical_key=add_wanted("weapon_critical");
    x_key=add_wanted("x");y_key=add_wanted("y");
    meter_key=add_wanted("healthmeter");meter_target_key=add_wanted("u_boss");boss_key=add_wanted("boss");
    for(unsigned i=0;i<12;++i)appearance_keys[i]=add_wanted(AppearanceNames[i]);
    for(unsigned i=0;i<20;++i){snprintf(b,sizeof(b),"button_%s",InputNames[i]);input_keys[i]=add_wanted(b);}
    pause_keys_ready=config.screens && MaxWanted-wanted_count>=4;
    if(pause_keys_ready) {
        pause_toggle_key=add_wanted("s_Toggle");pause_select_key=add_wanted("s_Select");
        pause_weapon_key=add_wanted("weaptext");pause_weapon_bg_key=add_wanted("weaptextbg");
    }
}
static Event event(Kind k,Context* c=nullptr) {
    Event e;e.kind=k;e.qpc=qpc();e.thread=GetCurrentThreadId();
    if(c){e.context=c->id;e.tick=c->tick;}
    return e;
}
static bool name_at(Context& c,uint16_t id,char* out,unsigned cap) {
    out[0]=0;if(!id)return true;
    uint32_t n=0;Addr strings=0,str=0;
    if(!read(c.table+0x14,n)||id>=n||n>65535||!read(c.table+0x1c,strings)||!read(strings+id*4,str))return false;
    return ct_safe_string(str,out,cap)==1;
}
static Context* get_context(Addr vm) {
    if(vm<0x10000 || vm>UINT32_MAX-0xa800)return nullptr;
    DWORD tid=GetCurrentThreadId();
    if(last_context && last_context->vm==vm && last_context->owner==tid)return last_context;
    if(registry.test_and_set(std::memory_order_acquire)){thread_skips.fetch_add(1);return nullptr;}
    Context* chosen=contexts.find(vm);
    if(!chosen) {
        Addr root=0,table=0;uint32_t n=0;
        if(read(vm+0x58,root)&&root&&read(vm+0x2f2c,table)&&table&&read(table+0x14,n)&&n<=65535) {
            chosen=contexts.append();
            if(chosen){
                chosen->vm=vm;chosen->root=root;chosen->table=table;chosen->owner=tid;
                chosen->id=next_context.fetch_add(1);read(root+0xe8,chosen->root_cookie);
            }else context_overflow.fetch_add(1,std::memory_order_relaxed);
        }else context_unready.fetch_add(1,std::memory_order_relaxed);
    }
    registry.clear(std::memory_order_release);
    if(!chosen)return nullptr;
    if(chosen->owner!=tid){thread_skips.fetch_add(1);return nullptr;}
    last_context=chosen;return chosen;
}
static void refresh_context(Context& c) {
    Addr root=0,table=0;uint32_t cookie=0,n=0;
    if(!read(c.vm+0x58,root)||!root||!read(c.vm+0x2f2c,table)||!table||!read(root+0xe8,cookie)||!read(table+0x14,n)||n>65535)return;
    if(root!=c.root||table!=c.table||cookie!=c.root_cookie||n<c.names_done) {
        c.root=root;c.table=table;c.root_cookie=cookie;c.names_done=1;c.names_count=0;
        memset(c.names,0,sizeof(c.names));memset(c.tables->classification,0,sizeof(c.tables->classification));
        memset(c.tables->evidence,0,sizeof(c.tables->evidence));
        memset(c.tables->pools,0,sizeof(c.tables->pools));for(auto& life:c.tables->lives)life={};
        for(auto& start:c.tables->effects)start={};
        for(auto& origin:c.tables->origins)origin={};
        c.tables->depth=0;c.tables->movement.begin();c.tables->clips.tick=0;
        for(auto& s:c.tables->contacts)s.phase=ContactPhase::Idle;
        for(auto& call:c.tables->dispatch)call={};
        c.tables->identities.clear();c.tables->writes.begin();memset(c.tables->sent_names,0,sizeof(c.tables->sent_names));c.id=next_context.fetch_add(1);c.tick=0;c.game=false;c.menu=false;c.pause_screen=false;c.announced=false;c.diag_names=0;
        c.scene_name[0]=0;c.scene_status=SceneStatus::Unknown;for(auto& value:c.scene_values)value={};
        c.scene_id=0;c.scene_serial=0;c.location=Location::Unknown;c.scene_reason=SceneReason::InvalidContext;c.scene_world=0;
    }
    c.names_count=n;
}
static void index_names(Context& c) {
    Addr strings=0;if(!read(c.table+0x1c,strings))return;
    const uint32_t end=(c.names_done+config.name_batch<c.names_count)?c.names_done+config.name_batch:c.names_count;
    for(;c.names_done<end;++c.names_done) {
        Addr str=0;char s[64];
        if(!read(strings+c.names_done*4,str)||ct_safe_string(str,s,sizeof(s))!=1)continue;
        c.tables->pools[c.names_done]=pool_name(s);
        uint32_t h=hash_name(s);
        for(unsigned slot=h&2047;wanted_hash[slot];slot=(slot+1)&2047) {
            auto j=wanted_hash[slot]-1;
            if(!c.names[j] && wanted[j].hash==h && !strcmp(wanted[j].name,s)){c.names[j]=uint16_t(c.names_done);break;}
        }
    }
    if(!c.game && !c.menu && !c.pause_screen && config.screens && c.names[main_menu_key] && member(memory,c.root,c.names[main_menu_key]).object)c.menu=true;
    if(!c.game && c.names[loader_key]) {
        auto v=member(memory,c.root,c.names[loader_key]);c.game=v.status==ReadStatus::Ok&&v.object;
    }
    // Pause runs in a separate VM while gameplay is suspended. Lobby and
    // selection also bind these two sounds at the root, but only pause has
    // both weapon text fields in its nested scripts. Stage IDs vary by mod.
    if(!c.game && !c.menu && !c.pause_screen && config.screens && pause_keys_ready &&
       c.names[pause_weapon_key] && c.names[pause_weapon_bg_key] &&
       c.names[pause_toggle_key] && c.names[pause_select_key]) {
        const auto toggle=member(memory,c.root,c.names[pause_toggle_key]);
        const auto select=member(memory,c.root,c.names[pause_select_key]);
        c.pause_screen=toggle.status==ReadStatus::Ok && toggle.type!=Undefined &&
                       select.status==ReadStatus::Ok && select.type!=Undefined;
    }
}
static Identity* identity(Context& c,Addr object,uint32_t cookie) {
    return c.tables->identities.observe(object,cookie,next_uid);
}
static Captured capture(Context& c,Value v,bool track=false) {
    Captured a;a.type=v.type;a.bits=v.bits;a.object=v.object;a.status=uint8_t(v.status);
    if(v.status!=ReadStatus::Ok)return a;
    if(v.type==String) {
        if(!(v.bits&65535)){a.string_status=1;return a;}
        uint32_t n=0;Addr strings=0,str=0;
        if(read(c.table+0x14,n)&&n<=65535&&(v.bits&65535)<n&&read(c.table+0x1c,strings)&&read(strings+(v.bits&65535)*4,str))
            a.string_status=uint8_t(ct_safe_string(str,a.text,sizeof(a.text)));
    }
    if(v.object && is_clip(v.type)) {
        if(read(v.object+0xe8,a.cookie)&&track)if(auto* x=identity(c,v.object,a.cookie))a.uid=x->uid;
    }
    return a;
}
static Captured capture_arg(Context& c,Addr array,unsigned i) {
    Addr a=0;RawValue r{};
    if(!read(array+i*4,a)||!read(a,r)){Captured bad;bad.status=uint8_t(ReadStatus::Fault);return bad;}
    return capture(c,from_raw(r),true);
}
static Frame* frame_for(Context* c) {for(Frame* f=current_frame;f;f=f->previous)if(f->context==c&&f->advanced)return f;return nullptr;}
RngOrigin rng_origin(Addr vm) {
    for(Frame* f=current_frame;f;f=f->previous) {
        if(f->context&&f->advanced&&(!vm||f->context->vm==vm))
            return {f->context->tick,f->context->parent_call,f->context->id,true};
    }
    return {};
}
// Called synchronously from ActionRandom before the operand changes. Use
// the existing dispatch stack even when no call_enter was selected.
void observe_rng_site(const RngOrigin& origin,uint64_t id,uint64_t stamp,
                      Addr vm,Addr state,Addr function,Addr opcode) {
    auto e=event(Kind::RngSite);
    e.call=id;e.qpc=stamp;e.context=origin.context;e.tick=origin.tick;
    if(!origin.scoped)e.flags=1;
    auto& site=*new(&e.rng_site) RngSite{};
    site.arg_status=ArgStatus::DispatchMismatch;
    bool direct=false;
    for(Frame* f=current_frame;origin.scoped&&f;f=f->previous) {
        auto* c=f->context;
        if(!f->advanced||!c||c->vm!=vm||c->id!=origin.context||c->tick!=origin.tick)continue;
        const Addr receiver=rng_receiver(memory,vm,state);
        Addr root=0,table=0;uint32_t cookie=0;
        if(!receiver||!read(vm+0x58,root)||root!=c->root||
           !read(vm+0x2f2c,table)||table!=c->table||
           !read(root+0xe8,cookie)||cookie!=c->root_cookie)break;
        const auto& t=*c->tables;
        if(t.depth&&t.depth<=TraceDepth) {
            const auto& d=t.dispatch[t.depth-1];
            Addr target=0;
            direct=d.receiver==receiver&&function&&
                   table_find(memory,state+0x2c,d.name,target)==ReadStatus::Ok&&target==function;
            if(direct&&!name_at(*c,d.name,site.function,sizeof(site.function)))site.function[0]=0;
            if(direct){
                site.argc=d.argc;
                if(!d.argc)site.arg_status=ArgStatus::NoArgs;
                else rng_attach_args(site,t.rng_args[t.depth-1],memory,t.identities,vm,c->tick,
                    c->names[active_key],rng_dispatch_frame(memory,opcode,state,d.name,d.argc,d.arg));
            }
        }
        rng_attribute(site,memory,receiver,root,c->root_cookie,
                      t.identities.find(receiver),c->tick,c->names[active_key]);
        break;
    }
    rng_location(site,memory,function,opcode,direct);
    publish(e);
}
// The four spare slots above MaxArgs belong only to call / identity records.
static_assert(MaxArgs<=12&&MaxProps>=16);
static void role_state(Context& c,Addr o,Event& e){
    for(unsigned i=0;i<4;i++)e.values[12+i]=capture(c,member(memory,o,c.names[state_keys[i]]));
}
static void new_identity(Context& c,Addr object,const char* source,bool from_new,uint16_t family=0) {
    if(!object||object>UINT32_MAX-0x140)return;
    uint32_t type=0,cookie=0;
    if(!read(object+0x18,type)||!is_clip(type)||!read(object+0xe8,cookie))return;
    auto* x=identity(c,object,cookie);if(!x)return;
    if(!from_new&&x->pending_new){x->pending_new=false;return;}
    if(!from_new) {
        // InsertEnemy may fail when all slots are active. Verify the resulting alias.
        int32_t slot=0;if(!integer(member(memory,object,c.names[enemy_slot_key]),slot)||slot<1||slot>int(config.max_enemies))return;
        Addr world=c.root;
        for(unsigned i=0;i<config.path_count&&world;++i)world=member(memory,world,c.names[path_keys[i]]).object;
        if(!world||member(memory,world,c.names[enemy_keys[slot-1]]).object!=object)return;
        // Repeated insertion of an already tracked active object is not a new life.
        if(x->active_known&&x->active)return;
    }
    x->actor_tick=c.tick;
    x->walk_tick=x->reset_tick=0;x->walk_priority=0;
    x->weapons={};x->observed_potion_uses=0;x->uid=next_uid.fetch_add(1);x->active=true;x->active_known=true;x->pending_new=from_new;x->family=family;
    auto e=event(Kind::Identity,&c);e.object=object;e.cookie=cookie;e.uid=x->uid;strncpy(e.name,source,63);
    if(config.role_evidence){e.count=4;role_state(c,object,e);}
    publish(e);
}
static uint8_t classify(Context& c,uint16_t id) {
    uint8_t& cached=c.tables->classification[id];if(cached)return cached;
    char name[64];if(!name_at(c,id,name,sizeof(name)))return 0;
    if(config.player_names){
        if(!strcmp(name,"GetLocalGamerTag"))c.names[tag_keys.local_get]=id;
        if(!strcmp(name,"GetPlayerGamerTag"))c.names[tag_keys.player_get]=id;
    }
    uint8_t flag=0x80;
    if(config.trace_all)flag|=1;
    if(config.hitboxes&&(!strcmp(name,"f_MeleeCheckHit")||!strcmp(name,"f_ProjectileHit")||
        !strcmp(name,"f_ExplosionCheckHit")||!strcmp(name,"f_MagicExplosionCheckHit")||
        !strcmp(name,"f_StompCheckHit")||!strcmp(name,"f_FireBurnHit")))flag|=1;
    for(unsigned i=0;i<config.trace_count;++i)if(!strcmp(name,config.traces[i]))flag|=1;
    if(!strcmp(name,"f_NewEnemy"))flag|=2;
    if(!strcmp(name,"f_InsertEnemy"))flag|=4;
    if(config.weapon_calls && !strcmp(name,"f_WeaponStats"))flag|=9;
    if(config.weapon_calls && !strcmp(name,"f_Weapon"))flag|=16;
    if((config.effects||config.drops||detailed_health()||config.projectile_contacts)&&(!strcmp(name,"f_FX")||!strcmp(name,"f_ExtraFX")))flag|=32;
    if((config.effects&ExplosionBit)&&!strcmp(name,"f_Explosion"))flag|=64;
    if(!strcmp(name,"f_Damage"))c.game=true;
    if(!strcmp(name,"f_ChangeLevel"))flag|=1; // Always retain the requested destination and return.
    auto& code=c.tables->evidence[id];code=NoEvidence;
    if(config.role_evidence){
        if(!strcmp(name,"f_EnemyWalk"))code=Walk;
        else if(!strcmp(name,"f_EnemyClose"))code=Close;
        else if(!strcmp(name,"f_EnemyWalkInit")||!strcmp(name,"f_RangedWalkInit"))code=WalkInit;
        else if(!strcmp(name,"f_EnemyDie")||!strcmp(name,"f_EnemyDieStay")||!strcmp(name,"f_BeefyEnemyDie"))code=Death;
    }
    if(config.combat){
        if(!strcmp(name,"f_Damage"))code=Damage;
        else if(!strcmp(name,"f_Heal"))code=Heal;
        else if(!strcmp(name,"f_ShowVal"))code=ShowValue;
    }
    if(code>=Death)flag|=1;
    // These parents provide a before-use sample. They do not consume a
    // call trace slot or enable tracing of all player updates.
    if(detailed_health()){
        if(!strcmp(name,"f_CheckHealthPots"))code=AutoPot;
        else if(!strcmp(name,"f_PlayerClock")||!strcmp(name,"f_Punch")||!strcmp(name,"f_HorseAttack"))code=ManualPot;
    }
    if(!strcmp(name,"SetTextNumeric")||!strcmp(name,"SetTextboxAsInteger")){
        code=NumericSetter;
        if(config.screens)flag|=1;
    }
    if(config.sounds&&music_fade_out(name))code=MusicFadeOut;
    // Movement sampling is independent of the call trace budget.
    if(config.movement_trace&&!code)code=movement_method(name);
    cached=flag;return flag;
}
static void dump_properties(Context& c,Addr object,const char* label) {
    uint32_t h[2];if(!read(object+4,h)||h[0]>65535)return;
    for(unsigned i=0;i<h[0]&&i<128;++i){Entry p{};if(!read(h[1]+i*8,p))break;
        auto e=event(Kind::Property,&c);e.object=object;e.index=p.name;e.count=1;
        if(!name_at(c,p.name,e.name,sizeof(e.name)))strncpy(e.name,label,63);
        e.values[0]=capture(c,cell_value(memory,p.value));publish(e);
    }
    Addr child=0;if(!read(object+0xc8,child))return;
    for(unsigned i=0;child&&i<128;++i){uint16_t name=0;Addr next=0;
        if(child>UINT32_MAX-0xc0||!read(child+0xb2,name)||!read(child+0xbc,next))break;
        auto e=event(Kind::Property,&c);e.flags=1;e.object=object;e.index=name;e.count=1;
        name_at(c,name,e.name,sizeof(e.name));e.values[0]=capture(c,object_value(memory,child));publish(e);
        if(next==child)break;child=next;
    }
}
struct AttrClock{
    uint64_t start,available;
    static bool expired(void* data){
        const auto& t=*static_cast<AttrClock*>(data);
        return qpc()-t.start>=t.available;
    }
};
static bool announce_name(Context& c,uint16_t key,uint32_t& flags,bool value) {
    if(!key)return true;
    auto& bucket=c.tables->sent_names[key>>3];
    const uint8_t mask=uint8_t(1u<<(key&7));
    if(bucket&mask)return true;
    auto e=event(Kind::AttributeName,&c);
    e.index=key;
    Addr strings=0,str=0;uint32_t n=0;
    e.intern[0]=0;
    if(read(c.table+0x14,n)&&key<n&&n<=65535&&read(c.table+0x1c,strings)
       &&strings<=UINT32_MAX-4u*key&&read(strings+4u*key,str))
        e.flags=uint32_t(ct_safe_string(str,e.intern,AttrTextSize));
    if(!publish(e)){flags|=AttributeQueue;return false;}
    if(e.flags!=1)flags|=value?AttributeString:AttributeName;
    if(e.flags)bucket|=mask;
    return true;
}
// Only the owning simulation thread can have an active frame. Match a
// confirmed actor, not a slot number, before reading any dynamic property.
static void flush_writes(Context& c) {
    auto& w=c.tables->writes;
    if(!w.used)return;
    auto e=event(Kind::Writes,&c);
    e.count=w.used;e.flags=w.issues;
    for(unsigned i=0;i<w.used;i++)e.writes[i]=w.rows[i];
    if(!publish(e))w.issues|=AttributeQueue;
    w.used=0;
}
#include "clip_observer.inc"
static void note_write(Context& c,Identity& actor,uint16_t key,WriteCell before,WriteCell after){
    auto& w=c.tables->writes;
    if(before.status==ReadStatus::Fault||after.status==ReadStatus::Fault){w.issues|=AttributeRead;return;}
    if(!changed(before,after))return;
    const auto stamp=qpc();
    auto& row=w.rows[w.used++];
    row={++w.order,stamp,actor.uid,key,before,after};
    if(config.clip_trace)clip_write(c,actor,key,row.order);
    announce_name(c,key,w.issues,false);
    if(before.type==String)announce_name(c,uint16_t(before.bits),w.issues,true);
    if(after.type==String)announce_name(c,uint16_t(after.bits),w.issues,true);
    if(config.role_evidence&&key==c.names[state_keys[0]]){
        int32_t flag=0;
        if(integer({after.object,after.type,after.bits,after.status},flag)&&!flag)actor.reset_tick=c.tick;
    }
    if(w.used==WritesPerPage)flush_writes(c);
}
using SetMember=void(__thiscall*)(void*,uint32_t,const RawValue*);
static SetMember original_set;
static __declspec(noinline) void watch_assignment(Context& c,Identity& actor,void* self,uint32_t name,const RawValue* input){
    const auto tick=c.tick,uid=actor.uid;
    const Addr obj=actor.object;
    const auto key=uint16_t(name);
    uint32_t cookie=0;
    WriteCell old{};
    bool ok;
    {
        ObserveScope saved;
        ok=read(obj+0xe8,cookie)&&cookie==actor.cookie;
        if(ok)old=write_cell(memory,obj,key);
    }
    original_set(self,name,input);
    // A setter can cause re-entry. Never keep a live dictionary pointer
    // or even an Identity reference across the original assignment.
    ObserveScope saved;
    if(!ok||c.tick!=tick)return;
    auto* live=c.tables->identities.find(obj);
    uint32_t now=0;
    if(!live||live->uid!=uid||live->cookie!=cookie||!read(obj+0xe8,now)||now!=cookie)return;
    note_write(c,*live,key,old,write_cell(memory,obj,key));
}
// A setter can re-enter Key.isDown. Discard the old map on entry and
// discard any intermediate map on exit. Earlier query rows own their IDs.
struct BindingWrite {
    OrderedInputs* trace=nullptr;
    BindingWrite(Context* c,uint16_t id){
        if(!config.ordered_inputs||!c||!c->game||!id)return;
        bool relevant=id==c->names[active_key]||id==c->names[appearance_keys[7]]
            ||id==c->names[appearance_keys[9]];
        for(unsigned i=0;!relevant&&i<4;++i)relevant=id==c->names[player_keys[i]];
        for(unsigned i=0;!relevant&&i<config.path_count;++i)relevant=id==c->names[path_keys[i]];
        for(unsigned i=0;!relevant&&i<20;++i)relevant=id==c->names[input_keys[i]];
        if(relevant){trace=&c->tables->ordered;trace->cached=false;}
    }
    ~BindingWrite(){if(trace)trace->cached=false;}
};
static void watch_projectile_victim(Context&,void*,uint32_t,const RawValue*);
static void __declspec(noinline) actor_set(void* self,void*,uint32_t name,const RawValue* input){
    if(!current_frame||!current_frame->advanced||!enabled.load(std::memory_order_relaxed)){
        original_set(self,name,input);return;
    }
    HookCount guard;
    auto* c=current_frame->context;
    BindingWrite binding_write(c,uint16_t(name));
    if(c&&c->game&&enabled.load(std::memory_order_relaxed)&&uint16_t(name)){
        if(config.projectile_contacts&&uint16_t(name)==c->names[hit_keys[9]]&&
           c->tables->depth&&c->tables->depth<=TraceDepth){
            const auto& shot=c->tables->contacts[c->tables->depth-1];
            if(shot.phase==ContactPhase::Checking&&shot.shot==Addr(uintptr_t(self))){
                watch_projectile_victim(*c,self,name,input);return;
            }
        }
        if(!config.intra_tick){original_set(self,name,input);return;}
        auto* actor=c->tables->identities.find(Addr(uintptr_t(self)));
        if(actor&&actor->actor_tick&&c->tick>=actor->actor_tick&&c->tick-actor->actor_tick<=1&&
           (!actor->active_known||actor->active)){
            bool wanted_field=config.attributes.enabled;
            for(unsigned i=0;!wanted_field&&i<config.prop_count;++i)
                wanted_field=c->names[prop_keys[i]]==uint16_t(name);
            if(wanted_field){watch_assignment(*c,*actor,self,name,input);return;}
        }
    }
    original_set(self,name,input);
}

#include "audit.inc"
// A cohort of pages and its entity envelope always come from the same context
// owner. The worker checks ordinal continuity, UID and tick before accepting it.
static __declspec(noinline) void collect_attributes(Context& c,Event& entity,uint64_t& spent) {
    if(!capture_attributes(entity.flags))return;
    if(!entity.uid){entity.parent_call=AttributeNoIdentity;return;}
    const uint64_t limit=(qpc_frequency*config.attributes.budget_us)/1000000;
    if(spent>=limit){entity.parent_call=AttributeTime;return;}
    AttrClock clock{qpc(),limit-spent};
    auto& scratch=c.tables->scratch;
    AttributeScanner scan{memory,scratch,config.attributes,&clock,AttrClock::expired};
    for(unsigned i=0;i<3;++i)scan.stats[i]=c.names[stat_keys[i]];
    scan.run(entity.object);
    uint32_t flags=scan.issues;
    unsigned i=0;
    while(i<scan.count) {
        if(AttrClock::expired(&clock)){flags|=AttributeTime;break;}
        auto page=event(Kind::AttributePage,&c);page.uid=entity.uid;page.index=i;
        const unsigned take=(scan.count-i<AttrPerPage)?scan.count-i:AttrPerPage;
        for(unsigned j=0;j<take;++j){
            const auto& v=scratch.items[i+j];
            if(v.source!=Element&&v.source!=Length&&!announce_name(c,v.name,flags,false))break;
            if(v.type==String&&!announce_name(c,uint16_t(v.bits),flags,true))break;
            page.fields[j]=v;++page.count;
        }
        if((flags&AttributeQueue)||!publish(page)){flags|=AttributeQueue;break;}
        i+=page.count;
    }
    entity.aux=i;entity.parent_call=flags;
    spent+=qpc()-clock.start;
}
static bool emit_entity(Context& c,Addr object,unsigned slot,bool player,uint64_t stamp,Value boss,uint64_t& spent,uint32_t& tick_flags) {
    uint32_t type=0,cookie=0;if(!read(object+0x18,type)||!is_clip(type)||!read(object+0xe8,cookie))return false;
    auto active=member(memory,object,c.names[active_key]);int32_t a=0;bool known=integer(active,a);
    auto* id=c.tables->identities.observe(object,cookie,next_uid,known,a!=0,c.tick);
    auto e=event(Kind::Entity,&c);e.qpc=stamp;e.object=object;e.cookie=cookie;e.index=slot;e.flags=player?1:0;
    int32_t npc=0;integer(member(memory,object,c.names[appearance_keys[7]]),npc);
    if(player&&(slot>4||npc))e.flags|=4;
    if(id)e.uid=id->uid;else e.flags|=2;
    if(config.scenery)e.display=display_state(memory,object);
    if(id)id->actor_tick=c.tick;
    if(id&&!player&&config.role_evidence){
        if(id->walk_tick==c.tick)e.walk_rank=id->walk_priority;
        e.reset=id->reset_tick==c.tick&&c.tick;
    }
    e.count=config.prop_count;
    for(unsigned i=0;i<config.prop_count;++i)e.values[i]=capture(c,member(memory,object,c.names[prop_keys[i]]));
    if(id)e.weapons=id->weapons;
    if(config.motion){
        const auto body=displayed(memory,object,c.names[world_keys[12]]);
        e.pose=motion(memory,object,body);
        if(body&&!player&&config.enemy_parts&&(!known||a))
            sample_parts(memory,body,e.parts,[&](uint16_t id,char* text,unsigned cap){return name_at(c,id,text,cap);});
        if(body)nested_timeline(memory,body,c.names[world_keys[12]],c.names[laser_key],e.pose);
        // A stopped nested clip can be visible for many parent frames.
        if(body&&config.unnamed_frames&&e.pose.body_frames>1&&(!known||a))
            anonymous_inner(memory,body,e.pose);
        if(!body && e.pose.frame>1 && config.unnamed_frames)anonymous_timeline(memory,object,e.pose);
    }
    collect_attributes(c,e,spent);
    if(e.parent_call)tick_flags|=256;
    bool ok=publish(e);
    e.aux=0;e.parent_call=0;
    e.kind=Kind::Appearance;e.count=16;
    for(unsigned i=0;i<12;++i)e.values[i]=capture(c,member(memory,object,c.names[appearance_keys[i]]));
    // Same 16-bit clip instance name used in member() during child traversal.
    // Do not resolve a missing ID as frame 1 or reuse a prior life’s family.
    uint16_t instance=0;
    Value named{};
    if(!read(object+0xb2,instance))named.status=ReadStatus::Fault;
    else if(instance)named={0,String,instance,ReadStatus::Ok};
    e.values[12]=capture(c,named);
    if(boss.status==ReadStatus::Ok)boss={0,Bool,uint32_t(boss.object==object),ReadStatus::Ok};
    e.values[13]=capture(c,boss);
    e.values[14]=capture(c,id&&id->family?Value{0,String,id->family,ReadStatus::Ok}:Value{});
    e.values[15]=capture(c,member(memory,object,c.names[boss_key]));
    ok=publish(e)&&ok;
    if(player&&slot<=4) {
        e.kind=Kind::InputMapping;e.count=10;
        for(unsigned part=0;part<2;++part) {
            e.aux=part*10;
            for(unsigned i=0;i<10;++i)e.values[i]=capture(c,member(memory,object,c.names[input_keys[i+part*10]]));
            ok=publish(e)&&ok;
        }
    }
    return ok;
}
static void flush_movement(Context& c){
    auto& trace=c.tables->movement;
    if(!config.movement_trace||(!trace.report.used&&!trace.report.omitted))return;
    auto e=event(Kind::Movement,&c);
    new(&e.movement) MovementReport(trace.report);
    publish(e);
    trace.begin();
}
static void publish_queries(Context& c,Event& e) {
    e.kind=Kind::KeyQueries;e.count=10;e.aux=c.input.queries;e.call=c.input.invalid;
    for(unsigned i=0;i<10;++i)e.queries.masks[i]=i<5?c.input.queried_true[i]:c.input.queried_false[i-5];
    if(config.ordered_inputs)c.tables->ordered.detach(e.queries);
    publish(e);
}
static void observe_inputs(Context& c,bool begin) {
    Addr provider=0,vt=0,pool=0;
    bool valid=read(c.vm,provider)&&provider&&provider<=UINT32_MAX-0x87c&&read(provider,vt)&&
        vt==image_base+0x1ce844&&read(provider+0x878,pool)&&pool;
    auto bits=valid?input_snapshot(memory,pool):InputBits{};
    auto e=event(Kind::InputState,&c);e.object=pool;e.index=begin?0:1;e.count=10;
    if(!valid)e.flags|=1;
    for(unsigned i=0;i<10;++i){e.values[i].status=uint8_t(ReadStatus::Ok);e.values[i].type=Int;e.values[i].bits=i<5?bits.known[i]:bits.down[i-5];}
    publish(e);
    if(!begin)publish_queries(c,e);
}
static bool same_capture(const Captured& a,const Captured& b) {
    return a.type==b.type&&a.bits==b.bits&&a.object==b.object&&a.cookie==b.cookie&&a.uid==b.uid&&
        a.status==b.status&&a.string_status==b.string_status&&!strcmp(a.text,b.text);
}
static __declspec(noinline) void observe_scene(Context& c,Addr world) {
    Addr main=member(memory,c.root,c.names[main_key]).object;
    Addr loader=member(memory,c.root,c.names[loader_key]).object;
    auto path=member(memory,main,c.names[level_path_key]);
    auto loaded=member(memory,loader,c.names[loaded_key]);
    auto current=member(memory,main,c.names[main_function_key]);
    auto loading=member(memory,c.root,c.names[load_function_key]);
    uint32_t function_source=1;
    if(!is_function_reference(loading)) {
        Addr shared=0;
        if(read(c.vm+0x5c,shared)&&shared&&shared!=c.root)loading=member(memory,shared,c.names[load_function_key]);
        function_source=2;
    }
    bool function_known=is_function_reference(current)&&is_function_reference(loading);
    if(!is_function_reference(loading))function_source=0;
    int32_t ready=0;
    Captured values[6]={capture(c,path),capture(c,member(memory,c.root,c.names[level_id_key])),
        capture(c,loaded),capture(c,current),capture(c,loading),capture(c,object_value(memory,world))};
    // Zero world is absent, not an attempted read or a fabricated object.
    if(!world)values[5]=Captured{};
    SceneEvidence evidence;
    evidence.names_ready=c.names_done==c.names_count;
    evidence.path_complete=values[0].status==uint8_t(ReadStatus::Ok)&&values[0].type==String&&values[0].string_status==1;
    evidence.path=values[0].text;evidence.loader_flag_known=integer(loaded,ready);
    evidence.loader_ready=ready!=0;evidence.function_known=function_known;
    evidence.loading_function=function_known&&current.object==loading.object;evidence.world_present=world!=0;
    auto decision=decide_scene(evidence);
    scene_asset_name(evidence.path,evidence.path_complete,c.scene_name,sizeof(c.scene_name));
    c.scene_status=decision.location==Location::Loading?SceneStatus::Loading:
        evidence.names_ready&&evidence.path_complete&&evidence.loader_flag_known&&evidence.loader_ready&&
        evidence.function_known&&!evidence.loading_function?SceneStatus::Loaded:SceneStatus::Unknown;
    bool changed=!c.scene_id||c.location!=decision.location||c.scene_reason!=decision.reason||c.scene_world!=world;
    for(unsigned i=0;i<6;++i)if(!same_capture(c.scene_values[i],values[i]))changed=true;
    c.location=decision.location;c.scene_reason=decision.reason;
    if(!changed)return;
    auto e=event(Kind::SceneState,&c);e.scene_id=c.scene_serial+1;e.location=decision.location;e.scene_reason=decision.reason;
    e.scene_status=c.scene_status;strcpy(e.name,c.scene_name);
    e.object=world;e.index=function_source;e.count=7;
    for(unsigned i=0;i<6;++i)e.values[i]=values[i];
    e.values[6]=capture(c,member(memory,main,c.names[main_state_key]));
    if(publish(e)) {
        c.scene_id=e.scene_id;c.scene_serial=e.scene_id;c.scene_world=world;
        for(unsigned i=0;i<6;++i)c.scene_values[i]=values[i];
    } else c.scene_id=0; // Never reference state evidence that was not queued.
}
static void observe_camera(Context& c,Addr world) {
    Addr main=member(memory,c.root,c.names[main_key]).object;
    auto e=event(Kind::CameraState,&c);e.object=main;e.count=CameraFieldCount;e.scene_id=c.scene_id;
    Value values[CameraFieldCount];
    for(unsigned i=0;i<CameraFieldCount;++i) {
        values[i]=member(memory,camera_on_main(i)?main:c.root,c.names[camera_keys[i]]);
        e.values[i]=capture(c,values[i]);
    }
    // These are the scripts' logical world-space bounds, not interpolated pixels.
    if(!main)e.flags|=1;
    if(!world)e.flags|=2;
    if(c.scene_status!=SceneStatus::Loaded)e.flags|=4;
    if(!camera_bounds(values))e.flags|=8;
    if(c.names_done<c.names_count)e.flags|=16;
    publish(e);
}
// One pass over the world's current display list. Never search every slot by
// rescanning the same linked list. This pass runs after the actor snapshot.
static __declspec(noinline) void mark_drop(Context& c,unsigned pool,Addr object,uint32_t cookie) {
    auto& tables=*c.tables;
    auto& trace=tables.origins[pool];
    trace.object=object;trace.cookie=cookie;trace.created=c.tick;
    unsigned depth=tables.depth;
    trace.clipped=depth>TraceDepth||depth>DropNames+1;
    if(!depth||depth>TraceDepth)return;
    --depth; // skip f_FX itself
    while(depth && trace.count<DropNames){
        const auto& p=tables.dispatch[--depth];
        trace.names[trace.count++]=p.name;
        if(p.arg&&!trace.actor){
            char name[64]{};
            if(name_at(c,p.name,name,sizeof(name))&&(!strcmp(name,"f_EnemyDie")||!strcmp(name,"f_EnemyDieStay")||
                !strcmp(name,"f_BeefyEnemyDie")||!strcmp(name,"f_ImpStealDeath")||!strcmp(name,"f_GetPickup")||
                !strcmp(name,"f_GetWeapon")||!strcmp(name,"f_HitBarrel")||!strcmp(name,"f_ChestOpen")||!strcmp(name,"f_HitRoundTable")||!strcmp(name,"f_HitGeneral")||!strcmp(name,"f_AnimalGrabFruit")||!strcmp(name,"f_AnimalGrabSecretItem"))){
                const auto v=capture_arg(c,p.arg,0);
                if(is_clip(v.type)){
                    trace.actor=v.uid;
                    // This enclosing function has not yet cleared its drop fields.
                    if(trace.count==2&&v.object&&(!strcmp(name,"f_EnemyDie")||!strcmp(name,"f_HitBarrel")||!strcmp(name,"f_ChestOpen")||!strcmp(name,"f_HitGeneral")||!strcmp(name,"f_HitRoundTable"))){
                        auto assignment=[&](unsigned k)->int32_t{
                            auto key=c.names[world_keys[k]];
                            if(!key)return -1;
                            const auto field=member(memory,v.object,key);
                            int32_t x=0;
                            if(field.status==ReadStatus::Ok&&field.type==Undefined)return 0;
                            return integer(field,x)&&x>=0?x:-1;
                        };
                        trace.assigned_item=assignment(3);trace.assigned_weapon=assignment(11);
                    }
                }
            }
        }
    }
}
static __declspec(noinline) void flush_drop(Context& c,unsigned pool,const Event& drop){
    auto& trace=c.tables->origins[pool];
    if(!trace.object)return;
    if(trace.object==drop.object&&trace.cookie==drop.cookie&&c.tick>=trace.created&&c.tick-trace.created<=1){
        auto row=event(Kind::DropOrigin,&c);row.uid=drop.uid;row.index=drop.index;
        row.object=drop.object;row.cookie=drop.cookie;row.aux=trace.actor;row.call=trace.created;
        row.count=trace.count;row.flags=trace.clipped?1:0;
        row.shown=trace.assigned_item;
        row.parent_call=uint64_t(trace.assigned_weapon)+1;
        for(unsigned i=0;i<trace.count;++i){
            auto* dst=row.intern+64*i;
            if(!name_at(c,trace.names[i],dst,64)){dst[0]=0;row.flags|=2;}
        }
        publish(row);
    }
    trace={};
}
// Pickups and layered effects are pooled FX, omitted from the ordinary scenery walk. Record
// their live selectors and descendants separately, keyed by checkout.
static __declspec(noinline) bool observe_visual(Context& c,Addr object,uint64_t uid,uint64_t deadline) {
    auto page=event(Kind::VisualPage,&c);page.uid=uid;
    auto emit=[&](const DrawNode& n){
        if(page.count==DrawPage){
            if(!publish(page))return false;
            page.index+=page.count;page.count=0;
        }
        page.draw[page.count++]=n;return true;
    };
    page.flags=walk_level(memory,object,object,[](Addr,uint16_t,bool){return false;},
        [&]{return deadline && qpc()>=deadline;},emit)|DrawEnd;
    return publish(page)&&!(page.flags&DrawPartial);
}
static void observe_world(Context& c,Addr world,uint64_t stamp,uint64_t& spent,uint32_t& flags) {
    if(!config.animals&&!config.drops&&!config.projectiles&&!config.effects)return;
    const auto start=qpc(),limit=qpc_frequency*config.world_budget_us/1000000;
    const auto previous=spent;
    WorldKeys keys;
    for(unsigned i=0;i<WorldKeyCount;++i)keys.id[i]=c.names[world_keys[i]];
    Addr p=0;
    if(world>UINT32_MAX-0x140||!read(world+0xc8,p)){flags|=512;return;}
    for(unsigned guard=0;p;++guard){
        if(guard>=DrawLimit||(limit&&!(guard&7)&&qpc()-start-(spent-previous)>=limit)){flags|=512;break;}
        Addr o=p;uint16_t name=0;
        if(o>UINT32_MAX-0x140||!read(o+0xb2,name)||!read(o+0xbc,p)||o==p){flags|=512;break;}
        const unsigned key=c.tables->pools[name];
        // Scenery, including unnamed shapes, is sampled in the level tree.
        if(!key)continue;
        const bool animal=key<=MaxAnimals;
        if(animal?!config.animals:(!config.drops&&!config.projectiles&&!config.effects))continue;
        // Skip empty FX slots before doing any script property lookups.
        if(!animal){
            Addr first=0;if(!read(o+0xc8,first)){flags|=512;continue;}
            if(!first)continue;
        }
        WorldSample sample;
        auto& life=c.tables->lives[key];
        const bool tagged=!animal&&config.drops&&c.tables->effects[key-MaxAnimals].item_matches(memory,o);
        const Addr prior=tagged&&life.uid&&life.tick+1==c.tick&&life.object==o?life.token:0;
        const bool ordinary=(animal||config.drops)&&sample_world(memory,o,keys,animal,sample,tagged,prior);
        const bool shot=!ordinary&&!animal&&config.projectiles&&sample_projectile(memory,o,keys,sample);
        unsigned effect=0;Motion fx_pose{};uint16_t fx_label=0;
        if(!ordinary&&!shot){
            if(animal||!config.effects)continue;
            sample={};
            effect=sample_effect(memory,o,keys,c.tables->effects[key-MaxAnimals],config.effects,sample,fx_pose,fx_label);
            if(!effect)continue;
        }
        uint32_t cookie=0,token=0;
        if(!read(o+0xe8,cookie)||!read(sample.token+0xe8,token)){flags|=512;continue;}
        if(ordinary&&tagged&&!sample.item_selector&&!life.same(c.tick,o,sample,token))continue;
        if(life.uid&&life.tick==c.tick&&!life.provisional){flags|=512;continue;}
        const auto uid=life.same(c.tick,o,sample,token)?life.uid:next_uid.fetch_add(1);
        life={c.tick,uid,o,sample.token,token,sample.variant};
        auto e=event(Kind::Entity,&c);
        e.flags=effect?effect:animal?AnimalBit:shot?ProjectileBit:DropBit;
        e.index=animal?key:key-MaxAnimals;
        e.qpc=stamp;e.object=o;e.cookie=cookie;e.uid=uid;
        if(config.scenery)e.display=display_state(memory,o);
        if(effect){
            e.pose=fx_pose;
            const auto& fx=c.tables->effects[key-MaxAnimals];
            if(fx.measured&&fx.matches(o,cookie,fx_pose)){
                e.measured=true;e.critical=fx.critical;e.shown=fx.number;
            }
            if(fx_label&&!name_at(c,fx_label,e.name,sizeof(e.name)))e.name[0]=0;
        }else if(config.motion||shot)e.pose=motion(memory,o,sample.body,shot?0:animal?displayed(memory,sample.body,keys.id[12]):sample.item_selector);
        if(shot)selected_timeline(memory,sample.body,keys.id[12],e.pose);
        e.count=effect?(effect==DustBit||effect==TrailBit||effect==ExplosionBit||effect==ImpactBit||effect==OtherFxBit)?2:effect==AuraBit?3:effect==JumpBit?4:EffectCount:shot?ShotCount:12;
        for(unsigned i=0;i<e.count;++i)e.values[i]=capture(c,sample.values[i]);
        // Short-lived visuals have a compact field set. Do not scan
        // their pooled attributes or consume the actors' time budget.
        if(!effect)collect_attributes(c,e,spent);
        if(e.parent_call)flags|=256;
        if(e.flags==DropBit)flush_drop(c,key-MaxAnimals,e);
        if(!publish(e))flags|=32;
        // Every surviving object here is an occupied, enabled world slot.
        // Even a single-frame wrapper may hold independently animated clips
        // or a script-controlled mask. Capture their placement and playheads
        // under the same budget as the rest of the world.
        else if(config.motion && config.scenery &&
                !observe_visual(c,o,uid,limit?start+limit+(spent-previous):0))flags|=512;
    }
}
#include "player_names.inc"
#include "display_observer.inc"
static void snapshot(Context& c,uint64_t start,bool multiple) {
    Addr holder=0,loader=0;
    uint64_t t0=qpc();uint32_t flags=multiple?64:0,players=0,enemies=0;Addr world=c.root;
    Addr root_now=0,table_now=0;uint32_t cookie_now=0;
    if(!read(c.vm+0x58,root_now)||root_now!=c.root||!read(c.vm+0x2f2c,table_now)||table_now!=c.table||!read(c.root+0xe8,cookie_now)||cookie_now!=c.root_cookie) {
        auto e=event(Kind::TickEnd,&c);e.flags=128;e.parent_call=start;e.aux=qpc()-t0;publish(e);return;
    }
    if(c.names_done<c.names_count)flags|=1;
    for(unsigned i=0;i<config.path_count;++i) {
        auto v=member(memory,world,c.names[path_keys[i]]);
        if(v.status!=ReadStatus::Ok||!v.object){world=0;break;}world=v.object;
        // loader.game.game has two nested game clips. Backgrounds are
        // siblings of the outer one. Never ascend past the named loader.
        if(!std::strcmp(config.path[i],"loader")&&world!=c.root)loader=world;
        if(i+2==config.path_count)holder=world;
    }
    if(!world)flags|=2;
    observe_scene(c,world);
    observe_camera(c,world);
    int32_t count=0;bool valid_count=integer(member(memory,c.root,c.names[enemy_count_key]),count)&&count>=0;
    if(!valid_count){count=0;flags|=4;}
    if(count>int(config.max_enemies)){count=int(config.max_enemies);flags|=8;}
    uint64_t stamp=qpc(),attr_spent=0;uint32_t missing=0;
    if(world) {
        const auto meter=member(memory,c.root,c.names[meter_key]);
        const auto boss=member(memory,meter.object,c.names[meter_target_key]);
        bool meter_in_slots=false;
        for(unsigned category=0;category<2;++category) {
            unsigned total=category?unsigned(count):config.max_players;
            for(unsigned i=0;i<total;++i) {
                if((qpc()-t0-attr_spent)*1000000ull>uint64_t(config.snapshot_budget_us)*qpc_frequency){flags|=16;break;}
                auto v=member(memory,world,c.names[category?enemy_keys[i]:player_keys[i]]);
                if(v.status!=ReadStatus::Ok||!v.object){++missing;continue;}
                if(v.object==boss.object)meter_in_slots=true;
                if(!emit_entity(c,v.object,i+1,!category,stamp,boss,attr_spent,flags))flags|=32;
                if(category)++enemies;else ++players;
                unsigned diag_bit=category?4:2;
                if(config.diagnostic_properties && !(c.diag_names&diag_bit)) {
                    dump_properties(c,v.object,category?"enemy":"player");c.diag_names|=diag_bit;
                }
            }
            if(flags&16)break;
        }
        // A health-meter clip outside the normal aliases has no eN slot.
        // Reserve 0 for it and only sample positioned, readable clips.
        if(!meter_in_slots && boss.status==ReadStatus::Ok && boss.object && is_clip(boss.type)
           && !(flags&16) && (qpc()-t0-attr_spent)*1000000ull<=uint64_t(config.snapshot_budget_us)*qpc_frequency) {
            int32_t x=0,y=0;
            if(integer(member(memory,boss.object,c.names[x_key]),x)&&integer(member(memory,boss.object,c.names[y_key]),y)){
                if(!emit_entity(c,boss.object,0,false,stamp,boss,attr_spent,flags))flags|=32;
                ++enemies;
            }
        }
        observe_world(c,world,stamp,attr_spent,flags);
        observe_placements(c,world,holder,loader,flags);
    } else if(config.scenery && loader && c.scene_status==SceneStatus::Loaded) {
        // Maps have a loader.map playhead, with player tokens and UI as
        // stage siblings. Never run the gameplay slot scanner on that clip.
        const auto map=member(memory,loader,c.names[map_key]);
        if(map.status==ReadStatus::Ok && is_clip(map.type) &&
           verified_map(memory,loader,map.object)) {
            observe_placements(c,map.object,0,loader,flags,true);
        }
    }
    if(config.player_names)observe_player_names(c,loader?loader:member(memory,c.root,c.names[loader_key]).object);
    if(config.screens)observe_screen(c,world||c.location==Location::Map?loader:0,flags);
    auto e=event(Kind::TickEnd,&c);e.values[1].uid=c.tables->writes.order;e.values[1].bits=c.tables->writes.issues;e.object=world;e.flags=flags;e.count=enemies;e.index=players;
    e.scene_id=c.scene_id;e.location=c.location;e.scene_reason=c.scene_reason;
    e.scene_status=c.scene_status;strcpy(e.name,c.scene_name);
    e.values[2]=capture(c,member(memory,c.root,c.names[insane_key]));
    e.ping=player_ping(memory,Addr(image_base));
    e.uid=missing;e.call=c.calls_skipped;e.parent_call=start;e.aux=qpc()-t0;e.values[0].uid=attr_spent;
    uint32_t counter=0;read(c.vm+0x2f40,counter);e.cookie=counter;publish(e);
}

using NodeUpdate=void (__thiscall*)(void*,float);
using Advance=uint32_t (__thiscall*)(void*,uint32_t);
using CallMethod=void (__thiscall*)(void*,void*,uint32_t,int,void*,void*,void*);
static NodeUpdate original_node;
static Advance original_advance;
static CallMethod original_call;
static CallMethod original_key;
#include "sound.inc"
// Read the current script bindings instead of assigning calls from the
// *end* of the tick. A failed scan cannot rule out another player's code.
// Do not allocate an actor ID from a query or equate port numbers to slots.
static __declspec(noinline) bool query_bindings(Context& c,QueryBindings& mapping){
    if(!c.game||c.names_done<c.names_count)return false;
    Addr world=c.root;
    for(unsigned i=0;i<config.path_count;++i){
        const auto child=member(memory,world,c.names[path_keys[i]]);
        if(child.status!=ReadStatus::Ok||!child.object)return false;
        world=child.object;
    }
    for(unsigned i=0;i<4;++i){
        const auto actor=member(memory,world,c.names[player_keys[i]]);
        if(actor.status==ReadStatus::Missing)continue;
        if(actor.status!=ReadStatus::Ok||!actor.object||!is_clip(actor.type)||
           actor.object>UINT32_MAX-0x140)return false;
        int32_t active=0,npc=0;
        if(!integer(member(memory,actor.object,c.names[active_key]),active))return false;
        if(!active)continue;
        const auto role=member(memory,actor.object,c.names[appearance_keys[7]]);
        if(role.status!=ReadStatus::Missing&&!integer(role,npc))return false;
        if(npc)continue;
        // Account for a newly spawned player in shared bindings even when
        // the recorder has not established its identity yet.
        const auto* life=c.tables->identities.find(actor.object);
        uint32_t cookie=0;
        if(life&&life->actor_tick&&c.tick>=life->actor_tick&&c.tick-life->actor_tick<=1&&
           life->active_known&&life->active&&read(actor.object+0xe8,cookie)&&cookie==life->cookie)
            mapping.uids[i]=life->uid;
        for(auto key:input_keys){
            const auto v=member(memory,actor.object,c.names[key]);
            if(v.status==ReadStatus::Missing||(v.status==ReadStatus::Ok&&v.type==Undefined))continue;
            int32_t code=0;
            if(!integer(v,code))return false;
            mapping.bind(code,i+1);
        }
    }
    return true;
}
static void __fastcall hook_key(void* self,void*,void* vm,uint32_t name,int argc,void* args,void* result,void* abort_flag) {
    if(!enabled.load(std::memory_order_relaxed)||name!=8){original_key(self,vm,name,argc,args,result,abort_flag);return;}
    HookCount use;Context* c=nullptr;int32_t code=-1;bool have_code=false;
    {ObserveScope saved;
        if(current_frame&&current_frame->advanced&&current_frame->context&&current_frame->context->vm==Addr(uintptr_t(vm))) {
            c=current_frame->context;
            Addr arg=0;RawValue raw{};
            if(argc>0&&read(Addr(uintptr_t(args)),arg)&&arg&&read(arg,raw))have_code=integer(from_raw(raw),code);
        }
    }
    original_key(self,vm,name,argc,args,result,abort_flag);
    if(c&&enabled.load(std::memory_order_relaxed)) {ObserveScope saved;RawValue raw{};
        const bool have_result=read(Addr(uintptr_t(result)),raw)&&raw.type==Bool;
        const bool down=have_result&&(raw.payload&255)!=0;
        if(have_result)c->input.observed(unsigned(code),down);
        else {++c->input.invalid;++c->input.queries;}
        if(config.ordered_inputs){
            // Recognition can complete partway through the first gameplay
            // tick. Keep all returns in order. Only gameplay publishes them.
            // Without assignment tracking no cached binding is safe.
            c->tables->ordered.record(have_code,code,have_result,down,config.intra_tick,
                [&](QueryBindings& map){return query_bindings(*c,map);});
        }
    }
}
// The PAUSE movie can initialise before its sound properties resolve at the
// root. Check the complete authored stage after advancing. Single-graphic
// loading frames are insufficient. Studio independently checks its PAK
// against the observed screen tree before displaying any menu graphics.
static bool pause_layout(const Memory& m,Addr root) {
    if(!root||root>UINT32_MAX-0x140)return false;
    DrawClipTail stage{};
    if(!m.read(root+0xc4,stage)||!stage.first)return false;
    struct Part {uint16_t id,depth,frames;};
    auto matches=[&](const auto& parts){
        Addr object=stage.first;
        for(const auto& part:parts){
            DrawBase item{};
            if(!object||object>UINT32_MAX-0x140||!m.read(object+0x18,item)||
               item.id!=part.id||item.depth!=int(part.depth)-16384||
               is_clip(item.type)!=(part.frames!=0))return false;
            if(part.frames){
                DrawClipTail clip{};
                if(!m.read(object+0xc4,clip)||clip.parent!=root||clip.total!=part.frames)return false;
            }
            object=item.next;
        }
        // Dynamic children may follow the authored slots.
        DrawBase next{};
        return !object||(object<=UINT32_MAX-0x140&&m.read(object+0x18,next)&&next.depth>=0);
    };
    constexpr Part vanilla[]={{20,1,0},{556,2,264}};
    constexpr Part refracted[]={{619,1,1},{620,3,0},{626,4,1}};
    constexpr Part refracted_last[]={{54,1,0},{631,2,264}};
    constexpr Part troll[]={{186,1,0},{751,2,1},{753,3,1}};
    constexpr Part troll_last[]={{186,1,0},{753,3,1}};
    if(stage.total==4){
        if((stage.frame==2||stage.frame==4)&&matches(vanilla))return true;
        if(stage.frame==2)return matches(troll);
        if(stage.frame==3||stage.frame==4)return matches(troll_last);
    }else if(stage.total==5){
        if(stage.frame==2||stage.frame==4)return matches(refracted);
        if(stage.frame==5)return matches(refracted_last);
    }
    return false;
}
static void __fastcall hook_node(void* self,void*,float delta) {
    if(!enabled.load(std::memory_order_relaxed)){original_node(self,delta);return;}
    HookCount use;
    if(!enabled.load()){original_node(self,delta);return;}
    Context* c=nullptr;
    {ObserveScope saved;Addr vm=0;if(read(Addr(uintptr_t(self))+0x70,vm)&&vm)c=get_context(vm);if(c)refresh_context(*c);}
    Frame scope{current_frame,c,false,0,0};current_frame=&scope;
    original_node(self,delta);
    if(scope.advanced&&c&&enabled.load(std::memory_order_relaxed)) {
        ObserveScope saved;flush_writes(*c);flush_movement(*c);flush_clips(*c);
        if(config.screens&&!c->game&&!c->menu&&!c->pause_screen&&pause_layout(memory,c->root))
            c->pause_screen=true;
        if(c->game){snapshot(*c,scope.start,scope.advances>1);observe_inputs(*c,false);}
        else if(c->menu||c->pause_screen||config.paranoid){
            uint32_t flags=0;
            if(c->menu||c->pause_screen){observe_camera(*c,0);observe_screen(*c,0,flags);}
            auto e=event(Kind::TickEnd,c);e.values[2]=capture(*c,member(memory,c->root,c->names[insane_key]));e.parent_call=scope.start;e.flags=flags;
            if(c->menu||c->pause_screen){strcpy(e.name,c->pause_screen?"pause":"menu");e.location=Location::Other;}
            publish(e);
        }
        else if(c->tick==1 || c->tick%300==0) {auto e=event(Kind::Diagnostic,c);strcpy(e.name,"context_without_game_world");e.object=c->root;publish(e);}
        if(config.paranoid)audit_snapshot(*c);
        if(config.rng_enabled)rng_tick({c->tick,c->parent_call,c->id,true},false,scope.boundary);
    }
    current_frame=scope.previous;
}
static __declspec(noinline) void before_advance(void* self) {
    HookCount use;if(!enabled.load())return;
    ObserveScope saved;Frame* f=current_frame;
    if(f&&f->context&&f->context->root==Addr(uintptr_t(self))) {
        auto& c=*f->context;
        if(f->advanced){
            flush_writes(c);flush_movement(c);flush_clips(c);
            // A second advance would otherwise discard the first trace
            // before the enclosing node has a chance to flush it.
            if(config.ordered_inputs&&c.game){auto queries=event(Kind::KeyQueries,&c);publish_queries(c,queries);}
            auto e=event(Kind::Diagnostic,&c);strcpy(e.name,"multiple_root_advances_in_node_update");publish(e);
        }
        c.tables->writes.begin();c.vm_order=0;
        ++c.tick;++f->advances;c.calls_this_tick=0;c.calls_skipped=0;f->advanced=true;f->start=qpc();index_names(c);
        c.input={};
        if(config.ordered_inputs)c.tables->ordered.begin();
        if(config.movement_trace)c.tables->movement.begin();
        if(config.clip_trace&&c.game)begin_clips(c);
        if(c.game)observe_inputs(c,true);
        if(config.diagnostic_properties&&!(c.diag_names&1)&&c.names_done==c.names_count){dump_properties(c,c.root,"root");c.diag_names|=1;}
        if(!c.announced){auto e=event(Kind::Context,&c);e.object=c.vm;e.cookie=c.root;e.count=c.names_count;publish(e);c.announced=true;}
        const bool sampled=c.game||c.menu||c.pause_screen;
        f->boundary=keep_boundary(c.tick,sampled,c.names_done<c.names_count,config.auxiliary_ticks);
        if(config.rng_enabled)rng_tick({c.tick,c.parent_call,c.id,true},true,f->boundary);
        if(f->boundary){
            auto e=event(Kind::TickBegin,&c);e.qpc=f->start;e.object=c.root;e.flags=(sampled||config.paranoid)?1:0;publish(e);
        }else auxiliary_skipped.fetch_add(1,std::memory_order_relaxed);
    } else unscoped_advances.fetch_add(1);
}
static uint32_t __fastcall hook_advance(void* self,void*,uint32_t frame) {
    if(!enabled.load(std::memory_order_relaxed))return original_advance(self,frame);
    if(uintptr_t(_ReturnAddress())==image_base+kAdvanceReturn)before_advance(self);
    if(!config.clip_trace||!current_frame||!current_frame->advanced||!current_frame->context||
       !enabled.load(std::memory_order_relaxed))return original_advance(self,frame);
    HookCount guard;
    if(!enabled.load())return original_advance(self,frame);
    auto& c=*current_frame->context;
    auto span=start_clip(c,Addr(uintptr_t(self)),ClipSource::Advance,0,c.parent_call);
    const auto result=original_advance(self,frame);
    if(span.index)finish_clip(c,span);
    return result;
}
#include "health_observer.inc"
#include "movement_observer.inc"
#include "projectile_observer.inc"
struct CallState {
    HealthEvent* health=nullptr;
    int8_t name_index=-1;bool local_name=false;
    uint8_t evidence=0;
    uint16_t priority=0;
    Addr observed=0;uint32_t observed_cookie=0;
    uint64_t observed_uid=0;
    uint32_t old_x=0,old_y=0;bool moving=false;
    Context* c=nullptr;uint8_t classification=0;uint64_t id=0,previous=0,begin=0;
    uint16_t fx_label=0;
    Addr draw_clip=0;uint32_t draw_cookie=0;
    bool traced=false;uint16_t birth_family=0;Addr birth_object=0;
};
// Keep event/FXSAVE buffers out of the stack frames retained through recursive AS calls.
static __declspec(noinline) void before_call(CallState& s,void* self,void* vm,uint32_t name,int argc,void* args) {
    ObserveScope saved;s.c=get_context(Addr(uintptr_t(vm)));auto* c=s.c;if(!c)return;
    s.classification=classify(*c,uint16_t(name));if(config.paranoid)s.classification|=1;
    s.evidence=c->tables->evidence[uint16_t(name)];
    if(config.sounds){
        const auto op=s.evidence==MusicFadeOut?FadeOutAction:music_op(uint16_t(name));
        if(op)sound_request(*c,op,Addr(uintptr_t(self)),uint16_t(name),argc,Addr(uintptr_t(args)),true);
    }
    if(config.drops||detailed_health()||config.rng_sites||config.movement_trace||config.projectile_contacts){
        const unsigned i=c->tables->depth++;
        if(i<TraceDepth){
            // Preserve the reported count even when the argument vector is unavailable.
            const auto count=uint16_t(argc>0&&argc<=1024?argc:0);
            c->tables->dispatch[i]={uint16_t(name),count,count?Addr(uintptr_t(args)):0u,Addr(uintptr_t(self))};
            if(config.rng_sites&&count)rng_snapshot_args(c->tables->rng_args[i],memory,c->tables->identities,
                c->vm,c->tick,c->names[active_key],Addr(uintptr_t(args)),count);
        }
    }
    if(config.projectile_contacts)projectile_dispatch(*c);
    if(config.player_names&&name&&argc==1&&args&&frame_for(c)&&
       (name==c->names[tag_keys.local_get]||name==c->names[tag_keys.player_get])){
        Addr a=0;RawValue r{};int32_t i=0;
        s.local_name=name==c->names[tag_keys.local_get];
        if(read(Addr(uintptr_t(args)),a)&&read(a,r)&&integer(from_raw(r),i)&&i>=0&&i<(s.local_name?8:4))
            s.name_index=int8_t(i);
    }
    if(s.evidence>=MoveH&&s.evidence<=BspIndex&&!begin_movement(*c,s.evidence))s.evidence=NoEvidence;
    if(s.evidence==AutoPot||s.evidence==ManualPot)begin_potion_scope(*c,s.evidence);
    // The numeric methods coerce their arguments, which can be strings.
    // Suppress those calls entirely on opt-out, even when trace_all is set.
    if(!config.player_names&&s.evidence==NumericSetter)s.classification&=uint8_t(~1u);
    if(s.evidence>=Walk&&s.evidence<=WalkInit&&argc>0&&frame_for(c)){
        const auto a=capture_arg(*c,Addr(uintptr_t(args)),0);
        if(a.uid&&is_clip(a.type)){
            int32_t wander=0,rank=0;
            auto read_key=[&](unsigned k){return member(memory,a.object,c->names[k]);};
            const bool known=integer(read_key(state_keys[0]),wander);
            if(known&&!wander){
                auto* p=identity(*c,a.object,a.cookie);
                if(p&&p->uid==a.uid)p->reset_tick=c->tick;
            }
            if(known&&wander&&s.evidence!=WalkInit){
                s.observed=a.object;s.observed_cookie=a.cookie;s.observed_uid=a.uid;
                int32_t walking=0;
                if(s.evidence==Walk&&integer(read_key(state_keys[1]),rank)&&rank>=1&&rank<=3
                   &&integer(read_key(walking_key),walking)&&walking){
                    auto x=read_key(x_key),y=read_key(y_key);
                    if(x.status==ReadStatus::Ok&&y.status==ReadStatus::Ok&&x.type==Float&&y.type==Float){
                        s.moving=true;s.priority=uint16_t(rank);s.old_x=x.bits;s.old_y=y.bits;
                    }
                }
            }
        }
    }
    // Modded impact selectors call f_Explosion with the checked-out FX
    // object. Bind only the current instance and its measured selector.
    if((s.classification&64)&&argc>0&&frame_for(c)){
        Addr a=0;RawValue raw{};uint16_t name_id=0;
        if(read(Addr(uintptr_t(args)),a)&&read(a,raw)&&is_clip(raw.type)&&raw.object&&
           raw.object<=UINT32_MAX-0x140&&read(raw.object+0xb2,name_id)){
            const unsigned pool=c->tables->pools[name_id];
            if(pool>MaxAnimals&&pool<=MaxAnimals+MaxEffects){
                auto& tag=c->tables->effects[pool-MaxAnimals];
                uint32_t cookie=0;
                Motion pose{};timeline(memory,raw.object,pose.frame,pose.frames);
                if(read(raw.object+0xe8,cookie)&&tag.matches(raw.object,cookie,pose)&&tag.kind==ImpactKind){
                    uint16_t frame=0,total=0;
                    timeline(memory,displayed(memory,raw.object,c->names[world_keys[12]]),frame,total);
                    if(frame&&frame<=total)tag.burst=frame;
                }
            }
        }
    }
    if((s.classification&32)&&argc>=4&&frame_for(c)){
        Addr a=0;RawValue raw{};
        if(read(Addr(uintptr_t(args))+3*4,a)&&read(a,raw)&&raw.type==String&&raw.payload<=65535)
            s.fx_label=uint16_t(raw.payload);
    }
    if((s.classification&16)&&argc>=1&&frame_for(c)){
        Addr a=0; RawValue raw{};
        if(read(Addr(uintptr_t(args)),a)&&read(a,raw)&&is_object(raw.type)&&raw.object&&raw.object<=UINT32_MAX-0x140&&
           is_clip(object_value(memory,raw.object).type)&&read(raw.object+0xe8,s.draw_cookie))s.draw_clip=raw.object;
    }
    // The stats function can run before a later assignment to actor.weapon.
    // Retain the argument on this life only, even when the call log is capped.
    if((s.classification&8)&&argc>=2&&frame_for(c)){
        auto actor=capture_arg(*c,Addr(uintptr_t(args)),0);
        if(actor.object&&actor.object<=UINT32_MAX-0x140&&is_clip(object_value(memory,actor.object).type)){
            uint32_t cookie=0;
            if(read(actor.object+0xe8,cookie))if(auto* id=identity(*c,actor.object,cookie)){
                auto& w=id->weapons;
                const auto arg=capture_arg(*c,Addr(uintptr_t(args)),1);
                int32_t stat=0;
                w.stat_tick=integer(Value{0,arg.type,arg.bits,ReadStatus(arg.status)},stat)?c->tick:0;
                w.stat=stat;
            }
        }
    }
    if((s.classification&2)&&argc>0) {
        const auto family=capture_arg(*c,Addr(uintptr_t(args)),0);
        if(family.type==String&&family.string_status==1)s.birth_family=uint16_t(family.bits);
    }
    if((s.classification&4)&&argc>0)s.birth_object=capture_arg(*c,Addr(uintptr_t(args)),0).object;
    // HUD refresh calls must not use up the gameplay call budget.
    if((s.classification&1)&&argc>=0&&argc<=1024&&(s.evidence==NumericSetter||c->calls_this_tick++<config.call_budget)) {
        auto e=event(Kind::CallEnter,c);s.id=next_call.fetch_add(1);s.previous=c->parent_call;c->parent_call=s.id;
        e.call=s.id;e.parent_call=s.previous;e.object=Addr(uintptr_t(self));e.index=name;e.aux=uint32_t(argc);s.begin=e.qpc;
        if(!frame_for(c))e.flags|=1;
        e.count=unsigned(argc)<MaxArgs?unsigned(argc):MaxArgs;if(unsigned(argc)>MaxArgs)e.flags|=2;
        name_at(*c,uint16_t(name),e.name,sizeof(e.name));
        for(unsigned i=0;i<e.count;++i)e.values[i]=capture_arg(*c,Addr(uintptr_t(args)),i);
        if(detailed_health()&&!(e.flags&1)&&(s.evidence==Damage||s.evidence==Heal)&&
           c->tables->depth&&c->tables->depth<=TraceDepth){
            s.health=&c->tables->health[c->tables->depth-1];
            *s.health={};s.health->present=true;s.health->damage=s.evidence==Damage;
        }
        if(e.count&&e.values[0].object&&is_clip(e.values[0].type)){
            const auto o=e.values[0].object;
            if(s.evidence==Death)role_state(*c,o,e);
            if(s.evidence==Damage||s.evidence==Heal){
                e.values[12]=capture(*c,member(memory,o,c->names[hp_key]));
                s.observed=o;s.observed_cookie=e.values[0].cookie;
                s.observed_uid=e.values[0].uid;
                if(s.evidence==Damage){
                    e.values[13]=capture(*c,member(memory,o,c->names[attacker_key]),true);
                    if(const auto by=e.values[13].object){
                        e.values[14]=capture(*c,member(memory,by,c->names[owner_key]),true);
                        e.values[15]=capture(*c,member(memory,by,c->names[critical_key]));
                        // Snapshot the identity's argument at dispatch. Later
                        // calls in this tick may switch the weapon again.
                        if(config.weapon_calls && e.values[13].uid)
                            if(auto* attacker=c->tables->identities.find(by))
                                if(attacker->cookie==e.values[13].cookie && attacker->uid==e.values[13].uid)
                                    e.weapons=attacker->weapons;
                    }
                }
                if(s.health)begin_health(*c,*s.health,e);
            }
            if(s.evidence==ShowValue&&e.count>=2){
                uint16_t n=0;int32_t number=0,crit=0;
                auto scalar=[](const Captured& v){return Value{0,v.type,v.bits,ReadStatus(v.status)};};
                if(read(o+0xb2,n)&&integer(scalar(e.values[1]),number)){
                    auto pool=c->tables->pools[n];
                    if(pool>MaxAnimals&&pool<=MaxAnimals+MaxEffects){
                        auto& fx=c->tables->effects[pool-MaxAnimals];
                        if(fx.object==o&&fx.cookie==e.values[0].cookie){
                            fx.number=number;fx.measured=true;
                            fx.critical=e.count>=4&&integer(scalar(e.values[3]),crit)&&crit!=0;
                        }
                    }
                }
            }
        }
        if(config.hitboxes&&e.count&&e.count<=3&&is_clip(e.values[0].type)&&e.values[0].object)
            check_geometry(*c,e);
        if(config.hitboxes&&e.count&&e.values[0].object&&is_clip(e.values[0].type)
            &&(e.measured||(!strcmp(e.name,"f_MeleeCheckHit")&&e.count==10))) {
            const Addr target=e.count>1&&is_clip(e.values[1].type)&&strcmp(e.name,"f_ProjectileHit")?e.values[1].object:0;
            e.hit.present=true;
            for(unsigned i=0;i<(target?HitCount:TargetStart);++i){
                const auto id=c->names[hit_keys[i]];
                if(!id)continue; // unresolved name, distinct from an absent property
                Addr obj=i<TargetStart?e.values[0].object:target,cell=0;
                if(!obj||obj>UINT32_MAX-0x140)continue;
                const auto state=table_find(memory,obj+4,id,cell);
                if(state==ReadStatus::Ok)hit_field(e.hit,i,cell_value(memory,cell),target);
                else if(state==ReadStatus::Missing)hit_field(e.hit,i,Value{},target);
            }
        }
        s.traced=publish(e);
        if(config.projectile_contacts&&s.traced&&!(e.flags&1)&&!strcmp(e.name,"f_ProjectileHit"))
            begin_projectile_check(*c,e);
        if(config.paranoid&&s.traced)for(unsigned start=MaxArgs;start<unsigned(argc);start+=MaxArgs){
            auto extra=event(Kind::VmArgs,c);extra.call=s.id;extra.index=start;extra.flags=e.flags;
            while(extra.count<MaxArgs&&start+extra.count<unsigned(argc)){
                unsigned i=extra.count++;extra.values[i]=capture_arg(*c,Addr(uintptr_t(args)),start+i);
            }
            if(!publish(extra))break;
        }
    } else if(s.classification&1)++c->calls_skipped;
}
static __declspec(noinline) void after_call(CallState& s,uint32_t name,void* result) {
    ObserveScope saved;auto* c=s.c;if(!c)return;
    if(s.evidence>=MoveH&&s.evidence<=BspIndex)end_movement(*c,s.evidence,result);
    if(s.name_index>=0)player_return(*c,s.name_index,s.local_name,result);
    if(s.evidence>=Walk&&s.evidence<=WalkInit&&s.observed&&s.observed_uid){
        uint32_t cookie=0;
        if(read(s.observed+0xe8,cookie)&&cookie==s.observed_cookie){
            auto* p=identity(*c,s.observed,cookie);
            if(p&&p->uid==s.observed_uid){
                int32_t wander=0;
                if(integer(member(memory,s.observed,c->names[state_keys[0]]),wander)){
                    if(!wander)p->reset_tick=c->tick;
                    else if(s.moving){
                        auto x=member(memory,s.observed,c->names[x_key]),y=member(memory,s.observed,c->names[y_key]);
                        if(x.status==ReadStatus::Ok&&y.status==ReadStatus::Ok&&x.type==Float&&y.type==Float&&
                           (x.bits!=s.old_x||y.bits!=s.old_y)){
                            p->walk_tick=c->tick;p->walk_priority=s.priority;
                        }
                    }
                }
            }
        }
    }
    if(s.draw_clip){
        uint32_t cookie=0;
        if(read(s.draw_clip+0xe8,cookie)&&s.draw_cookie==cookie){
            Addr owner=weapon_owner(memory,s.draw_clip,c->names[container_key]);
            uint16_t frame=0,total=0;timeline(memory,s.draw_clip,frame,total);
            if(owner&&frame&&frame<=total&&read(owner+0xe8,cookie))if(auto* id=identity(*c,owner,cookie)){
                id->weapons.draw_frame=frame;id->weapons.draw_tick=c->tick;
            }
        }
    }
    RawValue raw{};bool have_result=(s.classification&35)&&result&&read(Addr(uintptr_t(result)),raw);
    // Observe the existing dispatch result, independently of the trace
    // budget. Store no game references for the background writer.
    if((s.classification&32)&&have_result&&is_object(raw.type)&&raw.object&&raw.object<=UINT32_MAX-0x140){
        const Addr o=raw.object;
        uint16_t instance=0;
        if(read(o+0xb2,instance)&&is_clip(object_value(memory,o).type)){
            unsigned pool=c->tables->pools[instance];
            if(pool>MaxAnimals&&pool<=MaxAnimals+MaxEffects){
                auto& fx=c->tables->effects[pool-MaxAnimals];
                fx={};c->tables->origins[pool-MaxAnimals]={};
                // Even a new checkout of the same type in the very next
                // tick is a fresh occupant, including a recycled body.
                c->tables->lives[pool]={};
                char label[64]{};
                if(s.fx_label&&name_at(*c,s.fx_label,label,sizeof(label))&&read(o+0xe8,fx.cookie)){
                    fx.object=o;fx.label=s.fx_label;fx.kind=uint16_t(effect_kind(label));
                    if((config.drops||detailed_health())&&!strcmp(label,"item")){
                        fx.item_checkout=true;
                        if(config.drops)mark_drop(*c,pool-MaxAnimals,o,fx.cookie);
                        if(detailed_health())mark_delivery(*c,fx);
                    }
                    timeline(memory,o,fx.frame,fx.frames);
                }
            }
        }
    }
    if(config.projectile_contacts)
        end_projectile_dispatch(*c,have_result&&raw.type==Bool&&(raw.payload&255));
    if((s.classification&2)&&have_result&&is_clip(raw.type))new_identity(*c,raw.object,"f_NewEnemy_return",true,s.birth_family);
    if((s.classification&4)&&s.birth_object)new_identity(*c,s.birth_object,"f_InsertEnemy_return",false);
    if(s.id) {
        if(s.traced){auto e=event(Kind::CallExit,c);e.call=s.id;e.parent_call=s.previous;e.index=name;e.count=1;e.aux=qpc()-s.begin;
            if(!frame_for(c))e.flags|=1;
            if((s.evidence==Damage||s.evidence==Heal)&&s.observed&&s.observed_uid){
                // Measure the same life on both sides of the call. A new
                // checkout can reuse a clip without changing its address.
                uint32_t cookie=0;
                if(read(s.observed+0xe8,cookie)&&cookie==s.observed_cookie){
                    auto* life=identity(*c,s.observed,cookie);
                    if(life&&life->uid==s.observed_uid){
                        e.values[1]=capture(*c,member(memory,s.observed,c->names[hp_key]));
                        if(s.health)finish_health(*s.health,e.values[1],potion_counts(*c,s.observed),life->observed_potion_uses);
                    }
                }
            }
            if(s.health&&!(e.flags&1))e.health=*s.health;
            if(have_result)e.values[0]=capture(*c,from_raw(raw),true);else e.values[0].status=uint8_t(ReadStatus::Fault);
            publish(e);
        }
        c->parent_call=s.previous;
    }
    if((config.drops||detailed_health()||config.rng_sites||config.movement_trace||config.projectile_contacts)&&c->tables->depth){
        const unsigned idx=--c->tables->depth;
        if(idx<TraceDepth)c->tables->dispatch[idx]={};
    }
}
static void __fastcall hook_call(void* self,void*,void* vm,uint32_t name,int argc,void* args,void* result,void* abort_flag) {
    if(!enabled.load(std::memory_order_relaxed)){original_call(self,vm,name,argc,args,result,abort_flag);return;}
    HookCount use;
    if(!enabled.load()){original_call(self,vm,name,argc,args,result,abort_flag);return;}
    CallState state;before_call(state,self,vm,name,argc,args);
    ClipSpan span;
    if(config.clip_trace&&state.c&&(state.evidence!=NumericSetter||config.player_names)){
        span=start_clip(*state.c,Addr(uintptr_t(self)),ClipSource::Receiver,uint16_t(name),
                        state.traced?state.id:0,argc,Addr(uintptr_t(args)));
    }
    original_call(self,vm,name,argc,args,result,abort_flag);
    if(span.index)finish_clip(*state.c,span);
    after_call(state,name,result);
}
bool install_hooks(uintptr_t base,char* error,size_t n) {
    startup_checkpoint("name_keys_begin");
    image_base=base;prepare_names();
    struct H {uint32_t rva;void* hook;void** original;};
    H hooks[]={{kNodeUpdate,(void*)hook_node,(void**)&original_node},{kAdvance,(void*)hook_advance,(void**)&original_advance},{kCallMethod,(void*)hook_call,(void**)&original_call},{kKeyCall,(void*)hook_key,(void**)&original_key},{kSoundMethod,(void*)hook_sound,(void**)&original_sound},{kSetMember,(void*)hook_set,(void**)&original_set}};
    startup_checkpoint("minhook_initialize_begin");
    auto status=MH_Initialize();if(status!=MH_OK){snprintf(error,n,"MH_Initialize: %s",MH_StatusToString(status));return false;}
    for(auto& h:hooks) {
        if(h.rva==kSoundMethod&&!config.sounds)continue;
        if(h.rva==kSetMember&&!config.intra_tick&&!config.projectile_contacts)continue;
        startup_checkpoint("hook_create_begin",h.rva);
        status=MH_CreateHook((void*)(base+h.rva),h.hook,h.original);
        if(status!=MH_OK){snprintf(error,n,"MH_CreateHook RVA %x: %s",h.rva,MH_StatusToString(status));MH_Uninitialize();return false;}
        status=MH_QueueEnableHook((void*)(base+h.rva));
        if(status!=MH_OK){snprintf(error,n,"MH_QueueEnableHook: %s",MH_StatusToString(status));MH_Uninitialize();return false;}
    }
    if(config.rng_enabled&&!rng_create_hooks(error,n)){MH_Uninitialize();return false;}
    // Prepare the exit detour now, but arm it after the worker enables capture.
    if(!shutdown_create_hook(base,error,n)){MH_Uninitialize();return false;}
    startup_checkpoint("hook_enable_begin");
    status=MH_ApplyQueued();
    if(status!=MH_OK){snprintf(error,n,"MH_ApplyQueued: %s",MH_StatusToString(status));return false;}
    startup_checkpoint("hook_enable_ok");
    // Worker flushes installation status before allowing observation callbacks.
    return true;
}
}
