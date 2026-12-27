#include "telemetry.hpp"
#include <map>
#include "sound.hpp"
#include "artwork.hpp"
#include "json_quote.hpp"
#include <optional>
#include "attribute_writer.hpp"
#include "profile.hpp"
#include "rng.hpp"
#include "shutdown.hpp"
#include "log_sink.hpp"
#include "demo_timing.hpp"
#include "disk_guard.hpp"
#include "camera.hpp"
#include "inputs.hpp"
#include <bcrypt.h>
#include <fcntl.h>
#include <io.h>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <cmath>
#include <string>
#include <new>
#include <map>
#include <tuple>
#include <set>
#include <algorithm>

namespace ct {
HMODULE self_module;
uint64_t qpc_frequency;
static Ring<Event,8192>* queue;
static std::atomic<uint32_t> file_errors{0};
static LogSink* startup_file;
struct StartupSink {
    explicit StartupSink(LogSink* f){startup_file=f;}
    ~StartupSink(){startup_file=nullptr;}
};
uint64_t qpc(){LARGE_INTEGER t;QueryPerformanceCounter(&t);return uint64_t(t.QuadPart);}
bool publish(const Event& e){if(queue&&queue->push(e))return true;drops.fetch_add(1,std::memory_order_relaxed);return false;}
static unsigned split(char* src,char (*out)[64],unsigned cap,const char* separators) {
    unsigned n=0;char* ctx=nullptr;
    for(char* p=strtok_s(src,separators,&ctx);p&&n<cap;p=strtok_s(nullptr,separators,&ctx)) {
        while(*p==' '||*p=='\t')++p;
        size_t z=strlen(p);while(z&&(p[z-1]==' '||p[z-1]=='\t'))p[--z]=0;
        if(z&&z<64){strcpy(out[n++],p);}
    }return n;
}
static unsigned option(const wchar_t* path,const wchar_t* key,unsigned def,unsigned lo,unsigned hi) {
    auto x=GetPrivateProfileIntW(L"telemetry",key,def,path);return x<lo?lo:x>hi?hi:x;
}
static void option_text(const wchar_t* ini,const wchar_t* key,const wchar_t* def,char* dst,unsigned cap) {
    wchar_t w[1024];GetPrivateProfileStringW(L"telemetry",key,def,w,1024,ini);
    if(!WideCharToMultiByte(CP_UTF8,0,w,-1,dst,cap,nullptr,nullptr))dst[0]=0;
}
void read_config(const wchar_t* ini) {
    char b[1024];option_text(ini,L"properties",L"x,y,health,active,alive,health_max,body_y",b,sizeof(b));
    config.prop_count=split(b,config.props,MaxProps,",");
    option_text(ini,L"trace_functions",L"f_Damage,f_NewEnemy,f_InsertEnemy",b,sizeof(b));
    config.trace_count=split(b,config.traces,16,",");
    option_text(ini,L"world_path",L"loader.game.game",b,sizeof(b));
    config.path_count=split(b,config.path,8,".");
    config.max_enemies=option(ini,L"max_enemies",256,1,MaxEnemies);
    config.max_players=option(ini,L"max_players",10,10,MaxPlayers);
    config.name_batch=option(ini,L"name_batch",256,16,4096);
    config.call_budget=option(ini,L"call_budget",128,1,4096);
    config.snapshot_budget_us=option(ini,L"snapshot_budget_us",Config::DefaultSnapshotBudgetUs,100,10000);
    config.demo=option(ini,L"demo",0,0,1)!=0;
    config.ordered_inputs=!config.demo&&option(ini,L"ordered_inputs",0,0,1)!=0;
    config.compact_timing=option(ini,L"compact_timing",0,0,1)!=0;
    config.intra_tick=option(ini,L"intra_tick",1,0,1)!=0;
    config.role_evidence=option(ini,L"role_evidence",1,0,1)!=0;
    config.combat=option(ini,L"combat",1,0,1)!=0;
    config.scenery=option(ini,L"scenery",1,0,1)!=0;
    config.weapon_calls=option(ini,L"weapon_calls",1,0,1)!=0;
    config.motion=option(ini,L"animation_frames",1,0,1)!=0;
    config.enemy_parts=option(ini,L"enemy_parts",1,0,1)!=0;
    config.unnamed_frames=option(ini,L"unnamed_frames",1,0,1)!=0;
    config.animals=option(ini,L"animal_orbs",1,0,1)!=0;
    config.projectiles=option(ini,L"projectiles",1,0,1)!=0;
    config.effects=(option(ini,L"splash_magic",1,0,1)?SplashBit:0)|
        (option(ini,L"magic_aura",1,0,1)?AuraBit:0)|(option(ini,L"dust",1,0,1)?DustBit:0)|
        (option(ini,L"magic_jump",1,0,1)?JumpBit:0)|
        (option(ini,L"projectile_impacts",1,0,1)?ImpactBit:0)|(option(ini,L"other_fx",1,0,1)?OtherFxBit:0)|
        (option(ini,L"boomerang_trails",1,0,1)?TrailBit:0)|(option(ini,L"explosions",1,0,1)?ExplosionBit:0);
    config.auxiliary_ticks=option(ini,L"auxiliary_ticks",0,0,1)!=0;
    config.drops=option(ini,L"item_drops",1,0,1)!=0;
    config.placement_budget_us=option(ini,L"placement_budget_us",0,0,UINT32_MAX);
    config.world_budget_us=option(ini,L"world_budget_us",0,0,UINT32_MAX);
    config.attributes.stat_arrays=option(ini,L"stat_arrays",1,0,1)!=0;
    config.attributes.resistances=option(ini,L"resistances",0,0,1)!=0;
    config.attributes.enabled=option(ini,L"all_attributes",1,0,1)!=0;
    config.attributes.depth=option(ini,L"attribute_depth",0,0,4);
    config.attributes.children=option(ini,L"attribute_children",0,0,1)!=0;
    config.attributes.limit=option(ini,L"attribute_limit",AttrLimit,16,AttrLimit);
    config.attributes.budget_us=option(ini,L"attribute_budget_us",2500,100,15000);
    config.trace_all=option(ini,L"trace_all",0,0,1)!=0;
    config.diagnostic_properties=option(ini,L"diagnostic_properties",0,0,1)!=0;
    config.diagnostic_only=option(ini,L"diagnostic_only",0,0,1)!=0;
    config.rng_enabled=option(ini,L"rng_enabled",1,0,1)!=0;
    config.paranoid=option(ini,L"paranoid",0,0,1)!=0;
    config.sounds=option(ini,L"sounds",1,0,1)!=0;
    config.player_names=option(ini,L"player_names",1,0,1)!=0;
    config.screens=option(ini,L"screens",1,0,1)!=0;
    config.hitboxes=option(ini,L"hitboxes",1,0,1)!=0;
    config.flush_ms=option(ini,L"flush_ms",500,100,10000);
    if(config.paranoid){
        config.trace_all=config.rng_enabled=config.auxiliary_ticks=true;
        config.screens=config.hitboxes=config.scenery=config.intra_tick=true;
        config.motion=config.enemy_parts=config.unnamed_frames=config.weapon_calls=true;
        config.animals=config.drops=config.projectiles=config.combat=config.role_evidence=true;
        config.effects=EffectBits;
        config.attributes={true,true,true,4,AttrLimit,15000};
        config.snapshot_budget_us=15000;config.placement_budget_us=0;config.world_budget_us=0;
        config.max_enemies=MaxEnemies;config.max_players=MaxPlayers;
        config.call_budget=UINT32_MAX;config.name_batch=4096;
    }
    config.projectile_contacts=!config.demo&&config.hitboxes&&option(ini,L"projectile_contacts",0,0,1)!=0;
    if(!config.demo){
        config.clip_player=option(ini,L"clip_player",0,0,MaxPlayers+1);
        config.clip_enemy=option(ini,L"clip_enemy",0,0,MaxEnemies+1);
        config.clip_trace=config.clip_player||config.clip_enemy;
    }
    config.movement_trace=!config.demo&&option(ini,L"movement_trace",0,0,1)!=0;
    config.rng_sites=!config.demo&&config.rng_enabled&&option(ini,L"rng_sites",0,0,1)!=0;
}
static std::string num(uint64_t n){return std::to_string(n);}
static std::string addr(uint32_t n){char b[16];snprintf(b,sizeof(b),"\"0x%08x\"",n);return b;}
static std::string value(const Captured& v) {
    static const char* states[]={"missing","ok","fault","unsupported"};
    std::string r="{\"status\":"+quoted(states[v.status<4?v.status:3])+",\"type\":"+num(v.type);
    if(v.status!=uint8_t(ReadStatus::Ok))return r+"}";
    r+=",\"raw_bits\":"+addr(v.bits);
    if(v.type==Undefined)r+=",\"value\":null";
    else if(v.type==Bool)r+=std::string(",\"value\":")+((v.bits&255)?"true":"false");
    else if(v.type==Int)r+=",\"value\":"+std::to_string(int32_t(v.bits));
    else if(v.type==Float){float f;memcpy(&f,&v.bits,4);char b[48];snprintf(b,sizeof(b),"%.9g",double(f));r+=",\"value\":";r+=std::isfinite(f)?b:"null";}
    else if(v.type==String)r+=",\"name_id\":"+num(v.bits&65535)+",\"value\":"+quoted(v.text)+",\"string_status\":"+num(v.string_status);
    else if(is_object(v.type))r+=",\"object\":"+addr(v.object)+",\"allocation_cookie\":"+num(v.cookie)+",\"uid\":"+num(v.uid);
    return r+"}";
}
static AttributeWriter& attributes(){static AttributeWriter writer;return writer;}
static std::string evidence_state(const Event& e){
    std::string r="[";
    for(unsigned i=12;i<16;i++){
        if(i!=12)r+=',';
        const auto& v=e.values[i];
        if(v.status!=uint8_t(ReadStatus::Ok))return "null";
        if(v.type==Int)r+=std::to_string(int32_t(v.bits));
        else if(v.type==Bool)r+=(v.bits&255)?"1":"0";
        else if(v.type==Float){
            float f=0;memcpy(&f,&v.bits,4);if(!std::isfinite(f))return "null";
            char b[48];snprintf(b,sizeof(b),"%.17g",double(f));r+=b;
        }else return "null";
    }
    return r+"]";
}
#include "audio_writer.inc"
static std::string encode(const Event& e,uint64_t seq,demo::Timing& timing) {
    const char* type="diagnostic";
    switch(e.kind){case Kind::Context:type="context";break;case Kind::TickBegin:type="tick_begin";break;case Kind::TickEnd:type="tick_end";break;case Kind::Entity:type="entity";break;case Kind::CallEnter:type="call_enter";break;case Kind::CallExit:type="call_exit";break;case Kind::Identity:type="identity";break;case Kind::Property:type="property";break;case Kind::SceneState:type="scene_state";break;default:break;}
    if(e.kind==Kind::CameraState)type="camera_state";
    if(e.kind==Kind::Appearance)type="appearance";
    if(e.kind==Kind::InputMapping)type="input_mapping";
    if(e.kind==Kind::InputState)type="input_state";
    if(e.kind==Kind::Writes)type="attribute_writes";
    if(e.kind==Kind::DisplayPage)type="display_tree";
    if(e.kind==Kind::ScreenPage)type="screen_tree";
    if(e.kind==Kind::AttackPage)type="attack_tree";
    if(e.kind==Kind::VisualPage)type="visual_tree";
    if(e.kind==Kind::DropOrigin)type="drop_origin";
    if(e.kind==Kind::Sound)type="sound";
    if(e.kind==Kind::PlayerName)type="player_name";
    if(e.kind==Kind::DisplayText)type="display_text";
    if(e.kind==Kind::VmPage)type="vm_tree";
    if(e.kind==Kind::VmAssignment)type="vm_set";
    if(e.kind==Kind::VmFields)type="vm_fields";
    if(e.kind==Kind::VmArgs)type="vm_args";
    if(e.kind==Kind::VmSummary)type="vm_snapshot";
    if(e.kind==Kind::AttributeName)type="vm_name";
    if(e.kind==Kind::KeyQueries)type="key_queries";
    if(e.kind==Kind::ProjectileContact)type="projectile_contact";
    if(e.kind==Kind::ClipTrace)type="clip_trace";
    if(e.kind==Kind::Movement)type="movement_trace";
    if(e.kind==Kind::RngSite)type="rng_site";
    std::string r="{\"event\":"+quoted(type)+",\"seq\":"+num(seq);
    bool valid_tick=!((e.kind==Kind::CallEnter||e.kind==Kind::CallExit||e.kind==Kind::VmArgs||e.kind==Kind::Sound||e.kind==Kind::RngSite)&&(e.flags&1));
    timing.append_clock(r,type,e.context,e.tick,e.qpc,valid_tick);
    r+=",\"context\":"+num(e.context)+",\"thread\":"+num(e.thread)+",\"tick\":";
    r+=valid_tick?num(e.tick):"null";
    r+=",\"flags\":"+num(e.flags);
    switch(e.kind) {
    case Kind::Context:r+=",\"vm\":"+addr(e.object)+",\"root\":"+addr(e.cookie)+",\"names\":"+num(e.count);break;
    case Kind::TickBegin:r+=",\"root\":"+addr(e.object);break;
    case Kind::ProjectileContact:append_projectile_contact(r,e.parent_call,e.contact);break;
    case Kind::ClipTrace:append_clip_trace(r,e.uid,e.clips);break;
    case Kind::Movement:append_movement_trace(r,e.movement);break;
    case Kind::RngSite:r+=rng_site_fields(e.call,e.rng_site);break;
    case Kind::Writes:
        r+=",\"changes\":"+attributes().writes(e.context,e.writes,e.count);break;
    case Kind::TickEnd:
        append_player_ping(r,e.ping);
        if(e.values[2].status==uint8_t(ReadStatus::Ok))r+=",\"insane_mode\":"+value(e.values[2]);
        if(config.intra_tick)r+=",\"writes\":"+num(e.values[1].uid)+",\"write_flags\":"+num(e.values[1].bits);
        r+=",\"scene\":"+(e.name[0]?quoted(e.name):"null")+",\"scene_status\":"+quoted(scene_status_name(e.scene_status));
        r+=",\"scene_id\":"+num(e.scene_id)+",\"location\":"+quoted(location_name(e.location));
        r+=",\"world\":"+addr(e.object)+",\"players\":"+num(e.index)+",\"enemies\":"+num(e.count)+",\"missing_slots\":"+num(e.uid)+",\"skipped_calls\":"+num(e.call)+",\"begin_qpc\":"+num(e.parent_call)+",\"snapshot_qpc\":"+num(e.aux)+",\"attribute_qpc\":"+num(e.values[0].uid)+",\"native_update_counter\":"+num(e.cookie);break;
    case Kind::SceneState:
        r+=",\"scene\":"+(e.name[0]?quoted(e.name):"null")+",\"scene_status\":"+quoted(scene_status_name(e.scene_status));
        r+=",\"scene_id\":"+num(e.scene_id)+",\"location\":"+quoted(location_name(e.location))+
            ",\"reason\":"+quoted(scene_reason_name(e.scene_reason))+",\"world\":"+addr(e.object)+
            ",\"loading_function_source\":"+quoted(e.index==1?"root":e.index==2?"shared_scene":"unresolved")+
            ",\"level_path\":"+value(e.values[0])+",\"level_id\":"+value(e.values[1])+
            ",\"loader_loaded\":"+value(e.values[2])+",\"main_function\":"+value(e.values[3])+
            ",\"loading_function\":"+value(e.values[4])+",\"world_value\":"+value(e.values[5])+
            ",\"main_state\":"+value(e.values[6]);break;
    case Kind::Sound:r+=encode_audio(e);break;
    case Kind::PlayerName:
        r+=",\"slot\":"+num(e.index)+",\"port\":"+(e.count?num(e.count):"null")+",\"source\":"+quoted(e.name)+",\"name\":"+quoted(e.intern)+",\"string_status\":"+num(e.flags);break;
    case Kind::DisplayText:
        r+=",\"tree\":"+quoted(e.name)+",\"node\":"+num(e.index)+",\"text\":"+value(e.display_text.text)+",\"ntext\":"+value(e.display_text.id);
        append_native_text(r,e.display_text.native);
        break;
    case Kind::VmAssignment:
        r+=",\"order\":"+num(e.aux)+",\"call_id\":"+num(e.call)+",\"object\":"+addr(e.object)+",\"name\":"+quoted(e.name)+",\"name_id\":"+num(e.index)+",\"before\":"+value(e.values[0])+",\"input\":"+value(e.values[1])+",\"after\":"+value(e.values[2]);break;
    case Kind::AttributeName:
        r+=",\"id\":"+num(e.index)+",\"text\":"+quoted(e.intern);break;
    case Kind::VmFields:
        r+=",\"object\":"+addr(e.object)+",\"type\":"+num(e.cookie)+",\"first\":"+num(e.index)+",\"fields\":[";
        for(unsigned i=0;i<e.count;++i){const auto& v=e.fields[i];if(i)r+=',';
          r+="["+num(v.source)+","+num(v.name)+","+num(v.status)+","+num(v.type)+","+num(v.bits)+","+num(v.object)+","+num(v.cookie)+"]";}
        r+=']';break;
    case Kind::VmArgs:
        r+=",\"call_id\":"+num(e.call)+",\"first\":"+num(e.index)+",\"args\":[";
        for(unsigned i=0;i<e.count;++i){if(i)r+=',';r+=value(e.values[i]);}r+=']';break;
    case Kind::VmSummary:
        r+=",\"root\":"+addr(e.object)+",\"objects\":"+num(e.index)+",\"queued\":"+num(e.cookie)+",\"fields\":"+num(e.aux)+",\"setters\":"+num(e.uid);break;
    case Kind::DropOrigin:
        r+=",\"uid\":"+num(e.uid)+",\"slot\":"+num(e.index)+",\"object\":"+addr(e.object)+",\"allocation_cookie\":"+num(e.cookie)+
           ",\"checkout_tick\":"+num(e.call)+",\"source_uid\":"+num(e.aux)+
           ",\"assigned_item\":"+(e.shown<0?std::string("null"):num(e.shown))+
           ",\"assigned_weapon\":"+(e.parent_call?num(e.parent_call-1):std::string("null"))+",\"callers\":[";
        for(unsigned i=0;i<e.count;++i){if(i)r+=',';r+=quoted(e.intern+64*i);} r+=']';break;
    case Kind::VisualPage:
        r+=",\"uid\":"+num(e.uid)+",\"first\":"+num(e.index)+",\"nodes\":\""+draw_hex(e.draw,e.count)+"\",\"colours\":\""+colour_hex(e.draw,e.count)+"\"";break;
    case Kind::AttackPage:r+=",\"call_id\":"+num(e.call);[[fallthrough]];
    case Kind::ScreenPage:case Kind::VmPage:case Kind::DisplayPage:
        r+=",\"first\":"+num(e.index)+",\"nodes\":\""+draw_hex(e.draw,e.count)+"\",\"colours\":\""+colour_hex(e.draw,e.count)+"\"";break;
    case Kind::CameraState:
        r+=",\"source\":\"main_logical_bounds\",\"camera_object\":"+addr(e.object)+",\"scene_id\":"+num(e.scene_id)+",\"frame_valid\":"+(e.flags?"false":"true")+",\"properties\":{";
        for(unsigned i=0;i<CameraFieldCount;++i){if(i)r+=',';r+=quoted(CameraFields[i])+":"+value(e.values[i]);}r+='}';break;
    case Kind::Entity:
        r+=",\"role\":"+quoted(e.flags&ImpactBit?"impact":e.flags&OtherFxBit?"fx":e.flags&TrailBit?"boomerang_trail":e.flags&ExplosionBit?"explosion":e.flags&JumpBit?"magic_jump":e.flags&DustBit?"dust":e.flags&AuraBit?"aura":e.flags&SplashBit?"splash":e.flags&ProjectileBit?"projectile":e.flags&AnimalBit?"animal":e.flags&DropBit?"drop":e.flags&4?"ally":e.flags&1?"player":"enemy")+",\"slot\":"+num(e.index)+",\"object\":"+addr(e.object)+",\"allocation_cookie\":"+num(e.cookie)+",\"uid\":"+num(e.uid)+",\"properties\":{";
        if(e.flags&(AnimalBit|DropBit|ProjectileBit|EffectBits)){
            static_assert(ShotCount<=MaxProps);
            bool first=true;
            for(unsigned i=0;i<e.count&&i<((e.flags&EffectBits)?EffectCount:(e.flags&ProjectileBit)?ShotCount:12);++i){
                if(e.values[i].status==uint8_t(ReadStatus::Missing))continue;
                if(!first)r+=',';first=false;
                r+=quoted(WorldNames[(e.flags&EffectBits)?EffectKeys[i]:(e.flags&ProjectileBit)?ShotKeys[i]:i])+":"+value(e.values[i]);
            }
        } else for(unsigned i=0;i<e.count&&i<config.prop_count;++i){if(i)r+=',';r+=quoted(config.props[i])+":"+value(e.values[i]);}
        r+='}';r+=motion_json(e.pose,e.weapons,(e.flags&(EffectBits|ProjectileBit))!=0,(e.flags&DropBit)!=0);
        if(e.parts.count){
            r+=",\"body_parts\":{";
            for(unsigned i=0;i<e.parts.count;++i){
                const auto& p=e.parts.part[i];char numbers[100];
                std::snprintf(numbers,sizeof(numbers),":[%.9g,%.9g,%u,%u]",double(p.x),double(p.y),unsigned(p.frame),unsigned(p.total));
                if(i)r+=',';
                r+=quoted(p.name)+numbers;
            }
            r+='}';
        }
        if(e.walk_rank)r+=",\"walk_priority\":"+num(e.walk_rank);
        if(e.reset)r+=",\"wander_cleared\":true";
        if(e.display.valid)r+=",\"display_depth\":"+std::to_string(e.display.depth)+",\"display_visible\":"+(e.display.visible?"true":"false");
        if(e.measured)r+=",\"display_number\":"+std::to_string(e.shown)+",\"display_critical\":"+(e.critical?"true":"false");
        if((e.flags&EffectBits)&&e.name[0])r+=",\"fx_label\":"+quoted(e.name);
        if(capture_attributes(e.flags))r+=",\"attrs\":"+attributes().finish(e.context,e.tick,e.uid,uint32_t(e.aux),uint32_t(e.parent_call));
        break;
    case Kind::Appearance:
    case Kind::InputMapping:
        r+=",\"uid\":"+num(e.uid)+",\"slot\":"+num(e.index)+",\"properties\":{";
        for(unsigned i=0;i<e.count;++i){if(i)r+=',';r+=quoted(e.kind==Kind::Appearance?AppearanceNames[i]:InputNames[i+e.aux])+":"+value(e.values[i]);}r+='}';break;
    case Kind::InputState:
    case Kind::KeyQueries:
        r+=",\"source\":\"game_key_isdown\",\"phase\":"+quoted(e.kind==Kind::KeyQueries?"during_tick":e.index?"end":"begin");
        if(e.kind==Kind::KeyQueries)r+=",\"query_count\":"+num(e.aux)+",\"unrepresented_queries\":"+num(e.call);
        for(unsigned part=0;part<2;++part) {
            const char* label=e.kind==Kind::InputState?(part?"down_codes":"known_codes"):(part?"returned_false":"returned_true");
            r+=","+quoted(label)+":[";bool first=true;
            for(unsigned code=1;code<=150;++code){
                const unsigned word=part*5+(code-1)/32;
                const auto mask=e.kind==Kind::InputState?e.values[word].bits:e.queries.masks[word];
                if(mask&(1u<<((code-1)%32))){if(!first)r+=',';first=false;r+=num(code);}
            }
            r+=']';
        }
        if(e.kind==Kind::KeyQueries&&config.ordered_inputs)append_input_trace(r,e.queries,e.aux);
        break;
    case Kind::CallEnter:
        r+=",\"call_id\":"+num(e.call)+",\"parent_call_id\":"+num(e.parent_call)+",\"receiver\":"+addr(e.object)+",\"name\":"+quoted(e.name)+",\"name_id\":"+num(e.index)+",\"argc\":"+num(e.aux)+",\"args\":[";
        for(unsigned i=0;i<e.count&&i<MaxArgs;++i){if(i)r+=',';r+=value(e.values[i]);}r+=']';
        if(e.hit.present)r+=",\"hit_state\":"+hit_json(e.hit);
        if(e.measured){
            r+=",\"hazard\":{\"x\":"+value(e.values[12])+",\"y\":"+value(e.values[13])+",\"geyser\":"+value(e.values[14])+",\"zone_symbol\":"+num(e.cookie)+",\"zone_frame\":"+num(e.pose.body_frame)+",\"zone_frames\":"+num(e.pose.body_frames)+",\"range_x\":"+value(e.values[15])+",\"range_y\":"+value(e.values[11])+",\"h\":"+value(e.values[10])+",\"magic_type\":"+value(e.values[9])+",\"human\":"+value(e.values[8])+",\"friendly\":"+value(e.values[7])+",\"display_y\":"+(e.pose.root.valid&&std::isfinite(e.pose.root.ty)?std::to_string(e.pose.root.ty):"null")+motion_json(e.pose);
            if(!strcmp(e.name,"f_ProjectileHit")){
                if(e.count==1)r+=",\"owner\":"+value(e.values[1]);
                for(unsigned i=0;i<ShotGateKeyCount;++i)r+=","+quoted(ShotGateKeys[i])+":"+value(e.values[3+i]);
            }
            r+='}';
        }
        if(config.role_evidence&&(!strcmp(e.name,"f_EnemyDie")||!strcmp(e.name,"f_EnemyDieStay")||!strcmp(e.name,"f_BeefyEnemyDie")))
            r+=",\"death_state\":"+evidence_state(e);
        if(config.combat&&(!strcmp(e.name,"f_Damage")||!strcmp(e.name,"f_Heal"))){
            r+=",\"hp_before\":"+value(e.values[12]);
            if(e.values[13].uid)r+=",\"attacker_uid\":"+num(e.values[13].uid);
            if(e.values[13].uid && e.weapons.stat_tick)
                r+=",\"attacker_stats_id\":"+std::to_string(e.weapons.stat)+",\"attacker_stats_tick\":"+num(e.weapons.stat_tick);
            if(e.values[14].uid)r+=",\"owner_uid\":"+num(e.values[14].uid);
            if(e.values[15].status==uint8_t(ReadStatus::Ok))r+=",\"weapon_critical\":"+value(e.values[15]);
        }
        break;
    case Kind::CallExit:
        r+=",\"call_id\":"+num(e.call)+",\"parent_call_id\":"+num(e.parent_call)+",\"name_id\":"+num(e.index)+",\"duration_qpc\":"+num(e.aux)+",\"return\":"+value(e.values[0]);
        if(e.values[1].status==uint8_t(ReadStatus::Ok))r+=",\"hp_after\":"+value(e.values[1]);
        append_health_event(r,e.health);break;
    case Kind::Identity:r+=",\"source\":"+quoted(e.name)+",\"object\":"+addr(e.object)+",\"allocation_cookie\":"+num(e.cookie)+",\"uid\":"+num(e.uid);
        if(e.count==4)r+=",\"checkout_state\":"+evidence_state(e);break;
    case Kind::Property:r+=",\"object\":"+addr(e.object)+",\"name\":"+quoted(e.name)+",\"name_id\":"+num(e.index)+",\"value\":"+value(e.values[0]);break;
    default:r+=",\"message\":"+quoted(e.name)+",\"object\":"+addr(e.object);break;
    }
    return r+"}\n";
}
static bool line(LogSink* f,const std::string& s){if(f->append(1,s.data(),s.size()))return true;++file_errors;enabled=false;return false;}
// State metadata is recorded on change, on the writer thread only. The viewer
// resolves the last metadata record at/before the selected tick by context+UID.
static bool hash_file(const wchar_t* path,char out[65]);
static bool write_event(LogSink* f,const Event& e,uint64_t& sequence,Artwork& artwork,demo::Timing& timing) {
    if(e.kind==Kind::AttributeName){attributes().intern(e.context,uint16_t(e.index),e.intern,e.flags);if(!config.paranoid)return true;}
    if(e.kind==Kind::AttributePage){attributes().page(e.context,e.tick,e.uid,e.index,e.fields,e.count);return true;}
    using Key=std::tuple<uint32_t,uint64_t,uint32_t,uint64_t>;
    static std::map<Key,Event> cache;
    if(e.uid&&(e.kind==Kind::Appearance||e.kind==Kind::InputMapping)) {
        Key key{e.context,e.uid,uint32_t(e.kind),e.kind==Kind::InputMapping?e.aux:0};
        auto found=cache.find(key);
        if(found!=cache.end()) {
            const auto& old=found->second;
            if(old.index==e.index&&old.flags==e.flags&&old.count==e.count&&std::equal(old.values,old.values+e.count,e.values,same_value))return true;
        }
        if(cache.size()>=4096)cache.clear();
        cache[key]=e;
    }
    if(!line(f,encode(e,++sequence,timing)))return false;
    const bool pause_screen=e.kind==Kind::TickEnd&&!strcmp(e.name,"pause");
    if(pause_screen||e.kind==Kind::Context||e.kind==Kind::Appearance||
       (e.kind==Kind::Entity&&(e.flags&(AnimalBit|DropBit|ProjectileBit|EffectBits)))) {
        // Writer thread only. Use the same bounded, read-only file index as
        // the level path. No script text is used as a filesystem path.
        static std::set<std::string> checked;
        auto record=[&](const std::string& key) {
            // A new runtime can load a different MAIN in the same session.
            if(!checked.insert(key).second && (config.demo||e.kind!=Kind::Context))return true;
            auto hash=artwork.observe(key.c_str(),"",hash_file,key=="main");
            if(hash.empty())return true;
            return line(f,"{\"event\":\"actor_source\",\"pak\":"+quoted(key.c_str())+
                (hash.size()==64?",\"sha256\":" : ",\"status\":")+quoted(hash.c_str())+"}\n");
        };
        // Even a menu-only recording can be matched against MAIN. The first
        // appearance below is a fallback when a context event was missed.
        if(pause_screen)return record("pause");
        if(e.kind==Kind::Context)return record("main");
        if(e.kind==Kind::Entity)return record(e.flags&AnimalBit?"animals":"fx");
        if(!record("player")||!record("player_new")||!record("main"))return false;
        const auto& family=e.values[e.values[14].string_status==1?14:12];
        if(family.string_status==1&&family.text[0]=='e'&&family.text[1]=='_'){
            std::string key=std::string("e")+(family.text+2);
            // Some instance names differ from the movie actually loaded.
            // Keep exact replacements ahead of alternative filenames.
            const auto base=key.substr(0,key.find_last_not_of("0123456789")+1);
            if(base=="escorpion"&&!record("escorp"))return false;
            if(base=="ecornboss"&&!record("ecorn"))return false;
            if(key.size()>1 && key.size()<64 && key!="ehuman" &&
               key.find_first_not_of("abcdefghijklmnopqrstuvwxyz0123456789_")==std::string::npos){
                if(!record(key))return false;
                auto cut=key.find_last_not_of("0123456789");
                if(cut>0 && cut+1<key.size()&&!record(key.substr(0,cut+1)))return false;
            }
        }
    }
    if(e.kind==Kind::SceneState && e.scene_status==SceneStatus::Loaded){
        const auto evidence=artwork.observe(e.name,e.values[0].text,hash_file,true);
        if(!evidence.empty()){
            std::string row="{\"event\":\"art_source\",\"scene\":"+quoted(e.name)+
                 (evidence.size()==64?",\"sha256\":" : ",\"status\":")+quoted(evidence.c_str())+"}\n";
            return line(f,row);
        }
    }
    return true;
}
static void write_startup_checkpoint(const char* stage,uint32_t detail,const char* block) {
    // Called by the startup worker only. Flush each checkpoint before the next
    // operation so a startup crash is not hidden by the normal buffered writer.
    if(!startup_file)return;
    std::string record="{\"event\":\"startup\",\"stage\":"+quoted(stage)+",\"detail\":"+num(detail);
    if(block)record+=",\"block\":"+quoted(block);
    line(startup_file,record+",\"qpc\":"+num(qpc())+"}\n");
    if(!startup_file->flush())++file_errors;
}
void startup_checkpoint(const char* stage,uint32_t detail) {
    write_startup_checkpoint(stage,detail,nullptr);
}
static bool hash_file(const wchar_t* path,char out[65]) {
    BCRYPT_ALG_HANDLE alg=nullptr;BCRYPT_HASH_HANDLE hash=nullptr;FILE* f=nullptr;bool ok=false;
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
    if(BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)>=0) {
        f=_wfopen(path,L"rb");if(f){unsigned char b[65536];size_t n;ok=true;
            while((n=fread(b,1,sizeof(b),f))!=0)if(BCryptHashData(hash,b,ULONG(n),0)<0){ok=false;break;}
            if(ferror(f))ok=false;
            unsigned char digest[32];if(ok&&BCryptFinishHash(hash,digest,32,0)>=0){for(unsigned i=0;i<32;++i)snprintf(out+i*2,3,"%02x",digest[i]);}else ok=false;
            fclose(f);
        }BCryptDestroyHash(hash);
    }BCryptCloseAlgorithmProvider(alg,0);return ok;
}
// Return the first failing check, or nullptr when the loaded image matches.
const char* runtime_profile_mismatch(uintptr_t base) {
    IMAGE_DOS_HEADER dos{};
    IMAGE_NT_HEADERS32 nt{};
    if(!ct_safe_read(base,&dos,sizeof(dos)) || dos.e_magic!=IMAGE_DOS_SIGNATURE ||
       dos.e_lfanew<0 || dos.e_lfanew>4096 ||
       !ct_safe_read(base+dos.e_lfanew,&nt,sizeof(nt)))
        return "invalid_PE";
    if(nt.Signature!=IMAGE_NT_SIGNATURE || nt.FileHeader.Machine!=IMAGE_FILE_MACHINE_I386 ||
       nt.FileHeader.TimeDateStamp!=kTimestamp || nt.OptionalHeader.SizeOfImage!=kImageSize)
        return "PE_profile_mismatch";

    uint8_t bytes[256];
    for(const auto& block:kBlocks) {
        for(uint32_t offset=0;offset<block.size;) {
            uint32_t length=std::min<uint32_t>(sizeof(bytes),block.size-offset);
            if(!ct_safe_read(base+block.rva+offset,bytes,length))
                return block.name;
            for(uint32_t i=0;i<length;++i) {
                uint8_t mask=uint8_t(block.mask[offset+i]);
                if(((bytes[i]^uint8_t(block.bytes[offset+i]))&mask)!=0)
                    return block.name;
            }
            offset+=length;
        }
    }
    return nullptr;
}
static std::string stats(uint64_t seq,const char* type,bool low_space=false) {
    std::string reason;
    if(strcmp(type,"stats")) {
        bool exiting=normal_exit_seen.load(std::memory_order_acquire);
        reason=",\"stop_reason\":"+quoted(low_space?"low_disk_space":exiting?"normal_process_exit":file_errors.load()?"file_error":"stop_requested");
        if(exiting)reason+=",\"process_exit_code\":"+num(normal_exit_code.load());
    }
    return "{\"event\":"+quoted(type)+reason+",\"seq\":"+num(seq)+",\"qpc\":"+num(qpc())+",\"dropped_records\":"+num(drops.load())+",\"read_faults\":"+num(read_faults.load())+",\"thread_skips\":"+num(thread_skips.load())+",\"context_overflow\":"+num(context_overflow.load())+",\"context_unready\":"+num(context_unready.load())+",\"placement_timeouts\":"+num(placement_timeouts.load())+",\"unscoped_advances\":"+num(unscoped_advances.load())+",\"file_errors\":"+num(file_errors.load())+attributes().stats()+
        ",\"auxiliary_ticks_skipped\":"+num(auxiliary_skipped.load())+",\"rng_records\":"+num(rng_counters.records.load())+",\"rng_draws\":"+num(rng_counters.draws.load())+
        ",\"rng_random_calls\":"+num(rng_counters.calls.load())+",\"rng_reseeds\":"+num(rng_counters.seeds.load())+
        ",\"rng_dropped\":"+num(rng_counters.dropped.load())+",\"rng_read_faults\":"+num(rng_counters.read_faults.load())+
        ",\"rng_overlaps\":"+num(rng_counters.overlaps.load())+",\"rng_descriptor_mismatches\":"+num(rng_counters.descriptor_mismatches.load())+
        ",\"rng_initialization_observations\":"+num(rng_counters.initialization_observations.load())+
        ",\"rng_file_errors\":"+num(rng_counters.file_errors.load())+",\"rng_profile_samples\":"+num(rng_counters.samples.load())+
        ",\"rng_profile_qpc\":"+num(rng_counters.sample_qpc.load())+",\"rng_profile_max_qpc\":"+num(rng_counters.sample_max_qpc.load())+"}\n";
}
// Setup writes two UTF-8 lines: the installed plugins directory, then the
// chosen log directory. A different game installation keeps its own default.
// The destination must already be a local, ordinary directory. Never silently
// switch drives when a chosen recording disk is disconnected.
static bool local_recordings(const std::wstring& path) {
    if(path.size()<=3||path.size()>190||path[1]!=L':'||path[2]!=L'\\'||
       !((path[0]>=L'A'&&path[0]<=L'Z')||(path[0]>=L'a'&&path[0]<=L'z'))||
       path.find_first_of(L"/:\"<>|*?\r\n",2)!=std::wstring::npos)return false;
    const UINT kind=GetDriveTypeW(path.substr(0,3).c_str());
    if(kind!=DRIVE_FIXED&&kind!=DRIVE_REMOVABLE&&kind!=DRIVE_RAMDISK)return false;
    size_t start=3;
    for(;;){
        const size_t slash=path.find(L'\\',start);
        const auto part=path.substr(start,slash-start);
        if(part.empty()||part.back()==L'.'||part.back()==L' ')return false;
        const DWORD a=GetFileAttributesW(path.substr(0,slash).c_str());
        if(a==INVALID_FILE_ATTRIBUTES||!(a&FILE_ATTRIBUTE_DIRECTORY)||(a&FILE_ATTRIBUTE_REPARSE_POINT))return false;
        if(slash==std::wstring::npos)return true;
        start=slash+1;
    }
}
static bool recording_directory(const std::wstring& plugins,std::wstring& outdir) {
    wchar_t local[MAX_PATH];
    const DWORD used=GetEnvironmentVariableW(L"LOCALAPPDATA",local,MAX_PATH);
    if(!used||used>=MAX_PATH)return true;
    const auto file=std::wstring(local)+L"\\CastleTelemetryStudio\\recorder-folders.txt";
    const HANDLE config=CreateFileW(file.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,
        OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT,nullptr);
    if(config==INVALID_HANDLE_VALUE){
        const DWORD err=GetLastError();
        return err==ERROR_FILE_NOT_FOUND||err==ERROR_PATH_NOT_FOUND;
    }
    BY_HANDLE_FILE_INFORMATION info{};
    char bytes[2048];
    DWORD n=0;
    const bool ok=GetFileInformationByHandle(config,&info)&&
        !(info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))&&
        !info.nFileSizeHigh&&info.nFileSizeLow>0&&info.nFileSizeLow<=sizeof(bytes)&&
        ReadFile(config,bytes,info.nFileSizeLow,&n,nullptr)&&n==info.nFileSizeLow;
    CloseHandle(config);
    if(!ok||memchr(bytes,0,n))return false;
    std::wstring text(n,L'\0');
    const int size=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,bytes,n,text.data(),n);
    if(!size)return false;
    text.resize(size);
    const auto next=text.find(L'\n');
    if(next==std::wstring::npos)return false;
    auto owner=text.substr(0,next);
    if(!owner.empty()&&owner.back()==L'\r')owner.pop_back();
    if(owner.empty()||plugins.empty())return false;
    const auto here=plugins.substr(0,plugins.size()-1);
    if(CompareStringOrdinal(owner.c_str(),-1,here.c_str(),-1,TRUE)!=CSTR_EQUAL)return true;
    auto logs=text.substr(next+1);
    if(!logs.empty()&&logs.back()==L'\n'){
        logs.pop_back();
        if(!logs.empty()&&logs.back()==L'\r')logs.pop_back();
    }
    if(!local_recordings(logs))return false;
    outdir=logs;
    return true;
}
// Reserve the exact output name atomically. On a collision take a fresh
// counter reading, without changing the extension or opening the old file.
static FILE* new_recording(const std::wstring& directory,bool demo,std::wstring& path) {
    SYSTEMTIME st;GetSystemTime(&st);
    HANDLE h=INVALID_HANDLE_VALUE;
    for(unsigned attempt=0;attempt<8;++attempt){
        wchar_t leaf[128];
        const auto n=swprintf(leaf,128,L"\\telemetry-%04u%02u%02uT%02u%02u%02u-%lu-%llu",
            st.wYear,st.wMonth,st.wDay,st.wHour,st.wMinute,st.wSecond,
            GetCurrentProcessId(),(unsigned long long)qpc());
        if(n<=0||n>=128)return nullptr;
        path=directory+leaf+(demo?L".cctdemo":L".cctlog");
        h=CreateFileW(path.c_str(),GENERIC_WRITE,FILE_SHARE_READ,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(h!=INVALID_HANDLE_VALUE)break;
        const auto error=GetLastError();
        if(error!=ERROR_FILE_EXISTS&&error!=ERROR_ALREADY_EXISTS)return nullptr;
    }
    if(h==INVALID_HANDLE_VALUE)return nullptr;
    const int fd=_open_osfhandle(reinterpret_cast<intptr_t>(h),_O_BINARY|_O_WRONLY);
    if(fd==-1){CloseHandle(h);return nullptr;}
    FILE* file=_fdopen(fd,"wb");
    if(!file)_close(fd);
    return file;
}

DWORD WINAPI worker(void*) {
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);qpc_frequency=uint64_t(freq.QuadPart);
    wchar_t path[32768];DWORD len=GetModuleFileNameW(self_module,path,32768);if(!len||len>=32768)return 1;
    const std::wstring module(path);
    const auto dir=module.substr(0,module.find_last_of(L"\\/")+1);
    // Resolve the host executable, not this DLL: a plugin can live in a subfolder.
    len=GetModuleFileNameW(nullptr,path,32768);
    if(!len||len>=32768){OutputDebugStringW(L"CastleTelemetry: cannot resolve executable path\n");return 1;}
    std::wstring exe_path(path);auto exe_slash=exe_path.find_last_of(L"\\/");
    if(exe_slash==std::wstring::npos){OutputDebugStringW(L"CastleTelemetry: executable path has no directory\n");return 1;}
    // start_worker admits one worker per plugin. The startup update check is
    // independent of capture and available log space.
    const auto host=exe_path.substr(exe_slash+1);
    check_updates_at_start(module,host);
    std::wstring ini=dir+L"castle-telemetry.ini";read_config(ini.c_str());
    if(!GetPrivateProfileIntW(L"telemetry",L"enabled",1,ini.c_str()))return 0;
    audio_data=exe_path.substr(0,exe_slash+1)+L"data/";
    std::wstring outdir=exe_path.substr(0,exe_slash+1)+L"telemetry-logs";
    if(!recording_directory(dir,outdir)){
        OutputDebugStringW(L"CastleTelemetry: configured recording directory unavailable\n");
        return 2;
    }
    if(!CreateDirectoryW(outdir.c_str(),nullptr)&&GetLastError()!=ERROR_ALREADY_EXISTS){OutputDebugStringW(L"CastleTelemetry: cannot create output directory\n");return 2;}
    DiskGuard space;
    auto available=[&](uint64_t& bytes){
        ULARGE_INTEGER free_bytes{};
        if(!GetDiskFreeSpaceExW(outdir.c_str(),&free_bytes,nullptr,nullptr))return false;
        bytes=free_bytes.QuadPart;return true;
    };
    auto disk_ok=[&](uint64_t bytes){
        uint64_t free=0;
        const bool ok=available(free);
        return space.sample(ok,free,qpc(),bytes);
    };
    if(!disk_ok(0)){
        OutputDebugStringW(L"CastleTelemetry: skipped recording, insufficient or unknown free space\n");
        return 0;
    }
    std::wstring logpath;
    // 005: Pair the UTC clock with the monotonic counter in the file,
    // so copies and renames do not lose the wall-time reference.
    FILETIME started{};
    GetSystemTimeAsFileTime(&started);
    const uint64_t start_qpc=qpc();
    const uint64_t start_utc_ms=((uint64_t(started.dwHighDateTime)<<32)|started.dwLowDateTime)
        /10000ull-11644473600000ull;
    FILE* disk=new_recording(outdir,config.demo,logpath);
    if(!disk){OutputDebugStringW(L"CastleTelemetry: cannot create a new log\n");return 3;}
    // Only the writer formats/compresses data. Hooks retain their bounded rings.
    static char disk_buffer[1<<20];setvbuf(disk,disk_buffer,_IOFBF,sizeof(disk_buffer));
    LogSink sink;if(!sink.open(disk,config.demo)){OutputDebugStringW(L"CastleTelemetry: cannot initialize compressed log\n");return 3;}
    LogSink* f=&sink;StartupSink startup(f);
    std::optional<ScriptCapture> scripts;
    if(!config.demo&&!config.diagnostic_only){
        try { scripts.emplace(module); }
        catch(const std::bad_alloc&) {} // Recording takes priority over script capture.
    }
    Artwork artwork(exe_path.substr(0,exe_slash+1),scripts?&*scripts:nullptr);
    std::string header="{\"event\":\"session\",\"schema\":1,\"build\":\"analysis-1\",\"role_evidence\":"+(std::string(config.role_evidence?"true":"false"))+",\"combat\":"+(config.combat?"true":"false")+",\"scenery\":"+(config.scenery?"true":"false")+",\"shutdown_mode\":\"normal_process_exit\",\"exit_wait_ms\":"+num(kExitWaitMs)+",\"entry_mode\":"+quoted(startup_origin)+",\"diagnostic_only\":"+(config.diagnostic_only?"true":"false")+",\"tick_basis\":\"native_root_advance_in_node_update\",\"scene_detection\":\"script_path_loader_and_function\",\"rng_enabled\":"+(config.rng_enabled?"true":"false")+",\"rng_format\":\"CCTRNG01\",\"container\":\"CCTLOG01\",\"compression\":\"zstd-2\",\"rng_stream\":2,\"qpc_frequency\":"+num(qpc_frequency)+",\"pid\":"+num(GetCurrentProcessId())+",\"expected_exe_sha256\":"+quoted(kExeHash)+",\"properties\":[";
    for(unsigned i=0;i<config.prop_count;++i){if(i)header+=',';header+=quoted(config.props[i]);}
    header+="],\"trace_functions\":[";
    for(unsigned i=0;i<config.trace_count;++i){if(i)header+=',';header+=quoted(config.traces[i]);}
    header+="],\"display_tree_v1\":"+std::string(config.scenery?"true":"false")+",\"placement_budget_us\":"+num(config.placement_budget_us)+",\"auto_artwork\":false,\"trace_all\":"+std::string(config.trace_all?"true":"false")+",\"max_enemies\":"+num(config.max_enemies)+",\"call_budget\":"+num(config.call_budget)+",\"snapshot_budget_us\":"+num(config.snapshot_budget_us);
    // Only enabled recordings reach this point. Report the settings in use
    // after parsing, clamping and any paranoid-mode overrides.
    header+=",\"start_utc_ms\":"+num(start_utc_ms)+",\"start_qpc\":"+num(start_qpc);
    header+=",\"enabled\":true,\"max_players\":"+num(config.max_players)+",\"name_batch\":"+num(config.name_batch);
    header+=",\"diagnostic_properties\":"+std::string(config.diagnostic_properties?"true":"false");
    header+=",\"sounds\":"+std::string(config.sounds?"true":"false");
    header+=",\"player_names\":"+std::string(config.player_names?"true":"false");
    header+=",\"paranoid\":"+std::string(config.paranoid?"true":"false")+",\"screens\":"+(config.screens?"true":"false")+",\"hitboxes\":"+(config.hitboxes?"true":"false")+",\"flush_ms\":"+num(config.flush_ms);
    header+=",\"intra_tick\":"+std::string(config.intra_tick?"true":"false");
    if(config.combat&&!config.demo)header+=",\"health_events\":true";
    if(config.projectile_contacts)header+=",\"projectile_contacts\":true,\"projectile_contact_limit\":"+num(ProjectileContactLimit);
    if(config.clip_trace)header+=",\"clip_player\":"+num(config.clip_player)+",\"clip_enemy\":"+num(config.clip_enemy)+",\"clip_limit\":"+num(ClipLimit);
    if(config.movement_trace)header+=",\"movement_trace\":true,\"movement_limit\":"+num(MovementLimit);
    if(config.rng_sites)header+=",\"rng_sites\":true";
    if(config.ordered_inputs)header+=",\"ordered_inputs\":true,\"input_query_limit\":"+num(InputQueryLimit);
    header+=",\"demo\":"+std::string(config.demo?"true":"false");
    demo::Timing timing(config.demo,config.compact_timing,config.paranoid);
    timing.describe(header);
    if(scripts)header+=",\"script_capture\":true,\"script_scope\":\"gameplay\"";
    header+=",\"resistances\":"+std::string(config.attributes.resistances?"true":"false");
    header+=",\"enemy_parts\":"+std::string(config.motion&&config.enemy_parts?"true":"false");
    header+=",\"unnamed_frames\":"+std::string(config.motion&&config.unnamed_frames?"true":"false");
    header+=",\"stat_arrays\":"+std::string(config.attributes.stat_arrays?"true":"false");
    header+=",\"weapon_calls\":"+std::string(config.weapon_calls?"true":"false");
    header+=",\"animation_frames\":"+std::string(config.motion?"true":"false")+
        ",\"animal_orbs\":"+(config.animals?"true":"false")+",\"item_drops\":"+(config.drops?"true":"false")+
        ",\"splash_magic\":"+((config.effects&SplashBit)?"true":"false")+",\"magic_aura\":"+((config.effects&AuraBit)?"true":"false")+
        ",\"projectile_impacts\":"+((config.effects&ImpactBit)?"true":"false")+",\"other_fx\":"+((config.effects&OtherFxBit)?"true":"false")+
        ",\"boomerang_trails\":"+((config.effects&TrailBit)?"true":"false")+",\"explosions\":"+((config.effects&ExplosionBit)?"true":"false")+
        ",\"magic_jump\":"+((config.effects&JumpBit)?"true":"false")+",\"dust\":"+((config.effects&DustBit)?"true":"false")+
        ",\"projectiles\":"+(config.projectiles?"true":"false")+",\"auxiliary_ticks\":"+(config.auxiliary_ticks?"true":"false")+
        ",\"world_budget_us\":"+num(config.world_budget_us);
    header+=",\"damage_hp_after\":"+std::string(config.combat?"true":"false");
    header+=",\"disk_reserve_bytes\":"+num(DiskGuard::Reserve);
    header+=",\"all_attributes\":"+std::string(config.attributes.enabled?"true":"false")+
        ",\"attribute_depth\":"+num(config.attributes.depth)+",\"attribute_children\":"+(config.attributes.children?"true":"false")+
        ",\"attribute_limit\":"+num(config.attributes.limit)+",\"attribute_budget_us\":"+num(config.attributes.budget_us)+"}\n";
    line(f,header);f->flush();
    // The loader entry/proxy export pins us before CreateThread, before any unload race.
    startup_checkpoint("worker_started");
    startup_checkpoint("executable_hash_begin");
    char hash[65]{};
    if(!hash_file(exe_path.c_str(),hash)||strcmp(hash,kExeHash)) {
        line(f,"{\"event\":\"disabled\",\"reason\":\"executable_sha256_mismatch_or_unreadable\",\"actual_sha256\":"+quoted(hash)+"}\n");f->close();return 5;
    }
    startup_checkpoint("executable_hash_ok");
    uintptr_t base=uintptr_t(GetModuleHandleW(nullptr));
    const char* mismatch="not_checked";
    startup_checkpoint("runtime_profile_wait");
    for(unsigned i=0;i<1200&&!stop_requested;++i) {
        mismatch=runtime_profile_mismatch(base);
        if(!mismatch)break;
        if(i%20==0)write_startup_checkpoint("runtime_profile_waiting",i,mismatch);
        Sleep(100);
    }
    if(mismatch){line(f,"{\"event\":\"disabled\",\"reason\":\"runtime_profile_timeout_or_stop\",\"block\":"+quoted(mismatch)+"}\n");f->close();return 6;}
    startup_checkpoint("runtime_profile_ok");
    if(config.diagnostic_only){line(f,"{\"event\":\"diagnostic_complete\",\"hooks_installed\":false}\n");f->close();return 0;}
    startup_checkpoint("queue_allocation_begin");
    queue=new(std::nothrow) Ring<Event,8192>;
    if(!queue){line(f,"{\"event\":\"disabled\",\"reason\":\"queue_allocation_failed\"}\n");f->close();return 7;}
    startup_checkpoint("queue_allocation_ok");
    if(config.rng_enabled) {
        startup_checkpoint("rng_writer_prepare");
        if(!rng_prepare(base,nullptr,f)){line(f,"{\"event\":\"disabled\",\"reason\":\"rng_writer_setup_failed\"}\n");f->close();return 10;}
    }
    char error[256];
    if(!install_hooks(base,error,sizeof(error))){line(f,"{\"event\":\"disabled\",\"reason\":"+quoted(error)+"}\n");rng_finish(false);f->close();return 8;}
    line(f,"{\"event\":\"hooks_installed\",\"image_base\":"+addr(uint32_t(base))+",\"qpc\":"+num(qpc())+"}\n");f->flush();
    startup_checkpoint("observer_enable");
    if(file_errors.load()){rng_finish(false);f->close();return 9;}
    enabled.store(true,std::memory_order_release);
    if(!shutdown_arm(error,sizeof(error))) {
        enabled=false;
        line(f,"{\"event\":\"disabled\",\"reason\":"+quoted(error)+"}\n");
        stop_requested=true;
    }
    uint64_t sequence=0,last_flush=qpc(),last_stats=last_flush;
    bool recorded_tick=false;
    auto record=[&](const Event& event){
        if(!write_event(f,event,sequence,artwork,timing))return false;
        if(event.kind==Kind::TickEnd&&!(event.flags&128))recorded_tick=true;
        return true;
    };
    while(!stop_requested && !file_errors.load()) {
        if(space.due(qpc(),qpc_frequency,f->written())&&!disk_ok(f->written())){
            OutputDebugStringW(L"CastleTelemetry: stopping on low or unavailable disk space\n");
            break;
        }
        unsigned rng_batch=rng_drain();Event e;unsigned batch=0;
        while(batch++<1024&&queue->pop(e))if(!record(e))break;
        if(scripts&&scripts->pending()){
            std::string row;
            if(scripts->poll(row)&&!line(f,row))break;
        }
        auto now=qpc();
        if(now-last_flush>=qpc_frequency*config.flush_ms/1000){if(!f->flush())++file_errors;rng_flush();last_flush=now;}
        if(now-last_stats>=qpc_frequency){line(f,stats(++sequence,"stats"));last_stats=now;}
        Sleep(batch>1024||rng_batch>=4096?0:5);
    }
    enabled=false;
    // Never unpatch or unload under a callback. Keep the ring and pinned module alive.
    // A stalled game callback can prevent full draining; this is reported, not waited on forever.
    uint64_t deadline=qpc()+qpc_frequency*2;
    while(qpc()<deadline){Event e;while(queue->pop(e))record(e);rng_drain();if(!active_hooks.load())break;Sleep(5);}
    Event e;while(queue->pop(e))record(e);
    const bool drained=!active_hooks.load();
    rng_finish(drained);
    // Give queued captures a single short grace period for the whole queue,
    // then cancel unfinished jobs and mark any remaining gaps.
    if(scripts&&scripts->pending()&&!file_errors.load()&&!space.stopped&&disk_ok(f->written())){
        const auto end=GetTickCount64()+250;
        std::string row;
        while(scripts->pending()){
            if(scripts->poll(row,GetTickCount64()>=end)){
                if(!line(f,row))break;
            }else Sleep(1);
        }
    }
    const bool space_ok=disk_ok(f->written());
    const bool clean_exit=normal_exit_seen.load(std::memory_order_acquire)&&normal_exit_code.load()==0;
    line(f,stats(++sequence,drained?"stopped":"stopped_callbacks_pending",space.stopped));
    // LogSink::close flushes the final records and seals the container.
    if(!f->close())++file_errors;
    else if(recorded_tick&&clean_exit&&drained&&space_ok&&!space.stopped&&
            !file_errors.load()&&!rng_counters.file_errors.load())
        cache_art_on_exit(module,host,logpath);
    return 0;
}
}
