#pragma once
#include "core.hpp"
#include <cmath>
#include <cstdio>
#include <string>
namespace ct {
// The actor timeline selects a state. Its body often plays a separate pose.
// Keep both. A never-started timeline is reported as frame 1 by the VM.
struct DisplayState {
    int32_t depth=0;bool valid=false,visible=false;
};
// getDepth reads signed +0x20 at 0x51b3e8.
// _visible returns bit 7 of +0xec at 0x51bdde.
inline DisplayState display_state(const Memory& m,Addr o){
    DisplayState d;uint8_t flags=0;
    if(o && o<=UINT32_MAX-0x140 && m.read(o+0x20,d.depth)&&m.read(o+0xec,flags)){
        d.valid=true;d.visible=(flags&0x80)!=0;
    }
    return d;
}
struct LocalTransform {
    float x=0,y=0,tx=0,ty=0;
    bool valid=false,signed_x=false,explicit_angle=false;
    float angle=0;
};
struct Motion {
    uint16_t frame=0,frames=0,body_frame=0,body_frames=0;
    LocalTransform root,body,selector;
    uint16_t child_frame=0,child_frames=0,spin_frame=0,spin_frames=0;
    uint16_t prompt_frame=0,prompt_frames=0;
    uint16_t inner_frame=0,inner_frames=0,laser_frame=0,laser_frames=0;
};
inline void timeline(const Memory& m,Addr o,uint16_t& frame,uint16_t& count){
    uint16_t pair[2]{};
    if(o&&o<=UINT32_MAX-0xf6&&m.read(o+0xf2,pair)){
        frame=pair[0]?pair[0]:1;
        count=pair[1];
    }
}
// A few actions have no named body. Record a playhead only when there
// is exactly one unnamed direct movie child with a nontrivial timeline.
// Read through the same bounded display-list fields as displayed()/member().
// A partial, broken or ambiguous traversal deliberately yields no result.
inline Addr unique_animation(const Memory& m,Addr root,uint16_t& out_frame,uint16_t& out_count,
                             bool spin=false,bool allow_named=false) {
    if(!root||root>UINT32_MAX-0x140)return 0;
    Addr child=0,found=0;
    if(!m.read(root+0xc8,child))return 0;
    uint16_t frame=0,count=0;
    for(unsigned i=0;child&&i<32;++i) {
        Addr next=0,parent=0;uint16_t name=0;
        if(child>UINT32_MAX-0x140 || !m.read(child+0xbc,next) || child==next ||
           !m.read(child+0xb2,name))return 0;
        if(!name||allow_named){
            auto v=object_value(m,child);
            if(v.status!=ReadStatus::Ok)return 0;
            if(is_clip(v.type)){
                uint16_t pair[2]{};
                if(!m.read(child+0xc4,parent)||parent!=root||!m.read(child+0xf2,pair))return 0;
                // The two verified tornado variants pair an eight-frame layer
                // with a distinct 11- or 22-frame spinning clip.
                if(pair[1]>1 && (!spin || pair[1]==11 || pair[1]==22)) {
                    found=child;
                    if(count||pair[1]>4096||pair[0]>pair[1])return 0;
                    frame=pair[0]?pair[0]:1;
                    count=pair[1];
                }
            }
        }
        child=next;
    }
    if(child||!found)return 0;
    out_frame=frame;out_count=count;
    return found;
}
inline void anonymous_timeline(const Memory& m,Addr root,Motion& pose) {
    if(pose.body_frame)return;
    const auto action=unique_animation(m,root,pose.child_frame,pose.child_frames);
    // The sword lock has independent 5 and 2 frame timelines. Only accept
    // that exact unique pair. Studio independently verifies the artwork label.
    if(!action && root && root<=UINT32_MAX-0x140){
        Addr child=0;if(!m.read(root+0xc8,child))return;
        uint16_t five=0,two=0;
        for(unsigned i=0;child&&i<32;i++){
            uint16_t n=0;Addr next=0,parent=0;
            if(child>UINT32_MAX-0x140||!m.read(child+0xb2,n)||!m.read(child+0xbc,next)||next==child)return;
            if(!n&&is_clip(object_value(m,child).type)){
                if(!m.read(child+0xc4,parent)||parent!=root)return;
                uint16_t frame=0,total=0;timeline(m,child,frame,total);
                if(total>1){
                    if((total!=5&&total!=2)||!frame||frame>total)return;
                    auto& dest=total==5?five:two;
                    if(dest)return;
                    dest=frame;
                }
            }
            child=next;
        }
        if(!child&&five&&two){
            pose.child_frame=five;pose.child_frames=5;
            pose.inner_frame=two;pose.inner_frames=2;
        }
    }
    // The buried player prompt is a moving stick inside a stopped selector.
    if(!action||pose.child_frames!=41||pose.child_frame<30||pose.child_frame>37)return;
    uint16_t f=0,n=0;
    const auto selector=unique_animation(m,action,f,n);
    if(selector&&n==2&&f==1){
        uint16_t k=0,count=0;
        if(unique_animation(m,selector,k,count)&&count==9){
            pose.prompt_frame=k;pose.prompt_frames=count;
        }
    }
}
inline void anonymous_inner(const Memory& m,Addr body,Motion& p) {
    if(!body||p.inner_frame||p.laser_frame)return;
    const auto child=unique_animation(m,body,p.inner_frame,p.inner_frames);
    // Keep spinning after the anonymous outer clip stops on frame 15.
    if(child&&p.body_frames==2&&p.inner_frames==15)
        unique_animation(m,child,p.spin_frame,p.spin_frames,true);
}
inline LocalTransform transform(const Memory& m,Addr o) {
    // 0x51bcf7 -> 0x518ed0 (X) and 0x51bcfe (Y). Non-explicit axes
    // give only an unsigned magnitude. Do not infer facing in this case.
    struct Raw {float sx,sy,rotation,a,d,b,c,x,y;uint8_t set_x,set_y,set_angle,pad;} r;
    static_assert(offsetof(Raw,set_x)==0x24 && offsetof(Raw,x)==0x1c);
    if(!o||o>UINT32_MAX-0x50||!m.read(o+0x28,r))return {};
    auto magnitude=[](float a,float b){return std::sqrt(0.0001f*a*a+b*b)*100.f;};
    float x=r.set_x?r.sx:magnitude(r.a,r.b),y=r.set_y?r.sy:magnitude(r.d,r.c);
    if(!std::isfinite(x)||!std::isfinite(y))return {};
    // 0x51be11 -> 0x5185d0 reads +0x30 as degrees only with +0x4e set.
    return {x,y,r.x,r.y,true,r.set_x!=0,r.set_angle!=0,r.rotation};
}
// Direct named movie children only, with bounded traversal and no borrowed references.
struct BodyPart {char name[32]{};float x=0,y=0;uint16_t frame=0,total=0;};
struct BodyParts {BodyPart part[8]{};unsigned count=0;};
template<typename Resolve>
inline void sample_parts(const Memory& m,Addr body,BodyParts& parts,Resolve resolve){
    Addr it=0;parts.count=0;
    if(!body||body>UINT32_MAX-0x140||!m.read(body+0xc8,it))return;
    for(unsigned guard=0;it&&guard<32;++guard){
        Addr next=0,parent=0;uint16_t id=0;
        if(it>UINT32_MAX-0x140||!m.read(it+0xbc,next)||it==next||!m.read(it+0xb2,id))break;
        if(id&&m.read(it+0xc4,parent)&&parent==body&&is_clip(object_value(m,it).type)){
            BodyPart p;
            timeline(m,it,p.frame,p.total);
            if(p.frame&&p.frame<=p.total&&resolve(id,p.name,sizeof(p.name))&&p.name[0]&&
               std::strcmp(p.name,"punch_pt")&&std::strcmp(p.name,"zone")&&std::strcmp(p.name,"wall")&&
               std::strcmp(p.name,"hitzone")&&std::strcmp(p.name,"shadow_pt")){
                const auto tr=transform(m,it);
                if(tr.valid&&std::isfinite(tr.tx)&&std::isfinite(tr.ty)&&
                   std::fabs(tr.tx)<=10000&&std::fabs(tr.ty)<=10000){
                    for(unsigned i=0;i<parts.count;++i)
                        if(!std::strcmp(parts.part[i].name,p.name)){parts.count=0;return;}
                    if(parts.count==8){parts.count=0;return;}
                    p.x=tr.tx;p.y=tr.ty;
                    parts.part[parts.count++]=p;
                }
            }
        }
        it=next;
    }
    if(it)parts.count=0;
}
inline Motion motion(const Memory& m,Addr o,Addr body,Addr selector=0) {
    Motion v;
    timeline(m,o,v.frame,v.frames);
    timeline(m,body,v.body_frame,v.body_frames);
    v.root=transform(m,o);v.body=transform(m,body);v.selector=transform(m,selector);
    return v;
}
// A short body can be a selector rather than the moving timeline.
// Sample only direct named children. Never chase retained script references.
inline void nested_timeline(const Memory& m,Addr body,uint16_t body_key,uint16_t laser_key,Motion& v);
inline std::string motion_json(const Motion& v,const WeaponTrace& wt={},bool projectile=false,bool drop=false) {
    std::string s;
    if(v.frame)s+=",\"frame\":"+std::to_string(v.frame);
    if(v.frames)s+=",\"frames\":"+std::to_string(v.frames);
    if(v.body_frame)s+=",\"body_frame\":"+std::to_string(v.body_frame);
    if(v.body_frames)s+=",\"body_frames\":"+std::to_string(v.body_frames);
    if(v.child_frame && v.child_frames)
        s+=",\"child_frame\":"+std::to_string(v.child_frame)+",\"child_frames\":"+std::to_string(v.child_frames);
    if(v.prompt_frame&&v.prompt_frames)
        s+=",\"prompt_frame\":"+std::to_string(v.prompt_frame)+",\"prompt_frames\":"+std::to_string(v.prompt_frames);
    if(v.inner_frame&&v.inner_frames)
        s+=",\"inner_frame\":"+std::to_string(v.inner_frame)+",\"inner_frames\":"+std::to_string(v.inner_frames);
    if(v.spin_frame&&v.spin_frames)
        s+=",\"spin_frame\":"+std::to_string(v.spin_frame)+",\"spin_frames\":"+std::to_string(v.spin_frames);
    if(v.laser_frame&&v.laser_frames)
        s+=",\"laser_frame\":"+std::to_string(v.laser_frame)+",\"laser_frames\":"+std::to_string(v.laser_frames);
    auto emit=[&](const char* label,float f){
        if(!std::isfinite(f))return;
        char text[48];std::snprintf(text,sizeof(text),"%.9g",double(f));
        s+=",\"";s+=label;s+="\":";s+=text;
    };
    if(v.root.valid){
        if(drop && std::isfinite(v.root.tx) && std::isfinite(v.root.ty)){emit("display_x",v.root.tx);emit("display_y",v.root.ty);}
        emit("x_scale",v.root.x);emit("y_scale",v.root.y);
        if(v.root.signed_x&&v.root.x!=0)s+=v.root.x<0?",\"facing\":\"left\"":",\"facing\":\"right\"";
    }
    if(v.body.valid){
        emit("body_x_scale",v.body.x);emit("body_y_scale",v.body.y);
        if(projectile&&v.body.explicit_angle)emit("body_rotation",v.body.angle);
        emit("body_offset_x",v.body.tx);emit("body_offset_y",v.body.ty);
    }
    if(v.selector.valid){
        emit("selector_x_scale",v.selector.x);emit("selector_y_scale",v.selector.y);
        emit("selector_offset_x",v.selector.tx);emit("selector_offset_y",v.selector.ty);
    }
    if(wt.stat_tick)s+=",\"weapon_stats_id\":"+std::to_string(wt.stat)+",\"weapon_stats_tick\":"+std::to_string(wt.stat_tick);
    if(wt.draw_tick)s+=",\"weapon_draw_frame\":"+std::to_string(wt.draw_frame)+",\"weapon_draw_tick\":"+std::to_string(wt.draw_tick);
    return s;
}
// MAIN f_GetPlayerClip walks up to seven _parent links. Read the live
// container flag only. No call into the game, and no retained child pointer.
inline Addr weapon_owner(const Memory& m, Addr clip, uint16_t container){
    Addr parent=0;
    if(!clip||clip>UINT32_MAX-0xc8||!container||!m.read(clip+0xc4,parent))return 0;
    for(unsigned i=0;parent&&i<7;++i) {
        Addr outer=0,cell=0;
        if(parent>UINT32_MAX-0x140||!m.read(parent+0xc4,outer)||!outer||outer>UINT32_MAX-0x140||parent==outer)return 0;
        int32_t flag=0;
        if(table_find(m,outer+4,container,cell)==ReadStatus::Ok&&integer(cell_value(m,cell),flag)&&flag)
            return is_clip(object_value(m,parent).type)?parent:0;
        parent=outer;
    }
    return 0;
}
constexpr unsigned AnimalBit=8,DropBit=16,ProjectileBit=32,SplashBit=64,AuraBit=128,DustBit=256,JumpBit=512,
    TrailBit=1024,ExplosionBit=2048,ImpactBit=4096,OtherFxBit=8192,
    EffectBits=SplashBit|AuraBit|DustBit|JumpBit|TrailBit|ExplosionBit|ImpactBit|OtherFxBit,MaxAnimals=128,MaxEffects=1024;
constexpr const char* WorldNames[]={"x","y","animal_type","item_type","gem_type","active","body_y","owner","state","timer","h","weapon_type","body","item",
    "shadow_pt","projectile_type","speed_x","speed_y","speed_z","gravity","attack_pow","damage_type","hit_function","bounces","bounces_max",
    "splashattack","magic_type","magic_chain","current_chain","attack_type"};
constexpr unsigned WorldKeyCount=sizeof(WorldNames)/sizeof(*WorldNames);
constexpr unsigned ShotKeys[]={0,1,3,7,15,16,17,18,19,20,21,10,23,24};
constexpr unsigned ShotCount=sizeof(ShotKeys)/sizeof(*ShotKeys);
constexpr unsigned EffectKeys[]={0,1,26,7,25,20,27,28,29,21};
constexpr unsigned EffectCount=sizeof(EffectKeys)/sizeof(*EffectKeys);
static_assert(EffectCount<=ShotCount);
struct WorldKeys {uint16_t id[WorldKeyCount]{};};
inline uint16_t pool_name(const char* s) {
    const bool animal=!std::strncmp(s,"animal",6);
    if(!animal&&std::strncmp(s,"fx",2))return 0;
    s+=animal?6:2;
    if(*s<'1'||*s>'9')return 0;
    unsigned n=0;
    for(;*s;++s){
        if(*s<'0'||*s>'9')return 0;
        n=n*10+unsigned(*s-'0');
        if(n>(animal?MaxAnimals:MaxEffects))return 0;
    }
    return uint16_t(n+(animal?0:MaxAnimals));
}
// Display-list membership matters for reusable effect slots. An old item_type
// or an instance-table reference may survive after the effect changes.
inline Addr displayed(const Memory& m,Addr o,uint16_t id){
    Addr next=0;
    if(!o||o>UINT32_MAX-0x140||!id||!m.read(o+0xc8,next))return 0;
    for(unsigned n=0;next&&n<512;++n){
        Addr child=next;uint16_t key=0;
        if(child>UINT32_MAX-0xc0||!m.read(child+0xb2,key))return 0;
        if(key==id)return is_clip(object_value(m,child).type)?child:0;
        if(!m.read(child+0xbc,next)||next==child)return 0;
    }
    return 0;
}
inline void nested_timeline(const Memory& m,Addr body,uint16_t body_key,uint16_t laser_key,Motion& v) {
    if(!body||v.body_frames==0||v.body_frames>3)return;
    auto child=[&](uint16_t key,uint16_t& f,uint16_t& n) {
        timeline(m,displayed(m,body,key),f,n);
        if(n<2||f>n)f=n=0;
    };
    child(body_key,v.inner_frame,v.inner_frames);
    if(v.body_frames==3)child(laser_key,v.laser_frame,v.laser_frames);
}
// Projectiles and hit effects often leave body stopped at the type
// selector. Follow only a currently displayed child with a valid playhead.
// A named body takes precedence over an unambiguous anonymous timeline.
inline void selected_timeline(const Memory& m,Addr selector,uint16_t key,Motion& pose){
    if(!selector)return;
    const auto child=displayed(m,selector,key);
    timeline(m,child,pose.inner_frame,pose.inner_frames);
    if(pose.inner_frames<2||pose.inner_frames>4096||pose.inner_frame>pose.inner_frames){
        pose.inner_frame=pose.inner_frames=0;
        if(!child)anonymous_inner(m,selector,pose);
    }
}
struct WorldSample {
    Addr body=0,token=0,item_selector=0;
    int32_t variant=0;
    Value values[ShotCount]{};
};
inline bool sample_world(const Memory& m,Addr o,const WorldKeys& k,bool animal,WorldSample& s,bool confirmed_item=false,Addr previous_body=0) {
    if(!o||o>UINT32_MAX-0x140||!is_clip(object_value(m,o).type))return false;
    auto own=[&](unsigned i){
        Addr a=0;
        return table_find(m,o+4,k.id[i],a)==ReadStatus::Ok?cell_value(m,a):Value{};
    };
    int32_t active=0;
    if(animal && (!integer(own(5),active)||!active))return false;
    if(!integer(own(animal?2:3),s.variant)||s.variant<=0)return false;
    s.body=displayed(m,o,k.id[12]);
    s.item_selector=animal?0:displayed(m,s.body,k.id[13]);
    // A verified f_FX("item") checkout can replace the item selector as
    // it lands and remove it on blink frames. Keep the same live body.
    // Stale item_type alone never qualifies a pooled FX or starts a life.
    if(!animal&&!s.item_selector&&(!confirmed_item||!s.body||previous_body!=s.body))return false;
    s.token=animal?o:confirmed_item?s.body:s.item_selector;
    if(!s.token)return false;
    for(unsigned i=0;i<12;++i) {
        if((animal&&(i==3||i==4||i==11))||(!animal&&i==2))continue;
        s.values[i]=own(i);
    }
    int32_t x,y;
    return integer(s.values[0],x)&&integer(s.values[1],y);
}
// MAIN f_FX clears shadow_pt, hit_function, projectile_type, owner and
// attack_pow on checkout. item_type and speeds may be stale. f_Shoot
// and direct magic spawns attach an active shadow and a visible body.
// f_RemoveShadow detaches the shadow when the live flight ends.
inline bool sample_projectile(const Memory& m,Addr fx,const WorldKeys& k,WorldSample& s) {
    if(!fx||fx>UINT32_MAX-0x140||!is_clip(object_value(m,fx).type))return false;
    auto own=[&](Addr clip,unsigned key) {
        Addr a=0;
        return table_find(m,clip+4,k.id[key],a)==ReadStatus::Ok?cell_value(m,a):Value{};
    };
    const auto shadow=own(fx,14);
    int32_t active=0,x=0,y=0,speed=0,variant=0,power=0;
    if(shadow.status!=ReadStatus::Ok||!is_clip(shadow.type)||!shadow.object||
       shadow.object>UINT32_MAX-0x140||!integer(own(shadow.object,5),active)||!active)return false;
    const auto type=own(fx,15),hit=own(fx,22),label=own(fx,3);
    const bool typed=integer(type,variant)&&variant>0;
    const bool handler=hit.status==ReadStatus::Ok&&hit.type!=Undefined;
    const bool named=label.status==ReadStatus::Ok&&label.type==String;
    if(!typed&&!handler&&!(named&&integer(own(fx,20),power)))return false;
    s.body=displayed(m,fx,k.id[12]);
    if(!s.body||displayed(m,s.body,k.id[13]))return false; // drops use the same pool and shadows
    s.token=s.body;
    for(unsigned i=0;i<ShotCount;++i)s.values[i]=own(fx,ShotKeys[i]);
    if(!integer(s.values[0],x)||!integer(s.values[1],y)||
       !integer(s.values[5],speed)||!integer(s.values[6],speed))return false;
    // Numeric item_type belongs to an earlier pickup. Named item_type
    // can also survive a direct magic spawn, so art always keys on frames.
    if(!named)s.values[2]={};
    uint16_t frame=0,frames=0;timeline(m,fx,frame,frames);
    s.variant=-1-int32_t(frame); // disjoint from positive item variants
    return true;
}
// f_FX and f_ExtraFX return the checked-out fxN clip. Bind the
// fourth argument only to that allocation and the selected root frame.
// The variable table may retain old attack data long after "remove".
// A general impact can be a spark or a detonation. This intermediate
// value is never published as an entity flag.
constexpr unsigned ImpactKind=16384;
inline unsigned effect_kind(const char* name){
    if(!std::strcmp(name,"boomerangtrail"))return TrailBit;
    if(!std::strcmp(name,"impact_general"))return ImpactKind;
    if(!std::strncmp(name,"impact",6))return ImpactBit;
    if(!std::strcmp(name,"playerbombexplode")||!std::strcmp(name,"radialexplosion")||
       (!std::strncmp(name,"explosion",9)&&name[9]>='1'&&name[9]<='4'&&!name[10]))return ExplosionBit;
    if(!std::strcmp(name,"generaljump"))return JumpBit;
    if(!std::strcmp(name,"glowset"))return AuraBit;
    if(!std::strncmp(name,"dust_",5)||!std::strcmp(name,"dust1"))return DustBit;
    if(!std::strncmp(name,"area_",5)||!std::strcmp(name,"saracenwind")||
       !std::strcmp(name,"tornadodone")||!std::strcmp(name,"red_lightning"))return SplashBit;
    return 0;
}
struct FxStart {
    Addr object=0;
    uint32_t cookie=0;
    uint16_t frame=0,frames=0,label=0,kind=0,burst=0;
    int32_t number=0;bool measured=false,critical=false,item_checkout=false;
    bool animal_delivery=false;uint64_t delivery_uid=0;
    bool item_matches(const Memory& m,Addr o)const{
        if(!item_checkout||o!=object||!o||!cookie||!frame||frame>frames)return false;
        uint32_t current=0;uint16_t f=0,n=0;
        timeline(m,o,f,n);
        return f==frame&&n==frames&&m.read(o+0xe8,current)&&current==cookie;
    }
    bool matches(Addr o,uint32_t c,const Motion& p)const{
        return object==o&&cookie==c&&p.frame==frame&&p.frames==frames;
    }
};
inline unsigned sample_effect(const Memory& m,Addr o,const WorldKeys& keys,
                              const FxStart& start,unsigned enabled,WorldSample& s,Motion& pose,uint16_t& label){
    if(!o||o>UINT32_MAX-0x140)return 0;
    // An empty display list is the common case for unused slots.
    Addr first=0;if(!m.read(o+0xc8,first)||!first)return 0;
    uint32_t cookie=0;
    if(!m.read(o+0xe8,cookie)||!is_clip(object_value(m,o).type))return 0;
    auto own=[&](unsigned key){
        Addr cell=0;
        return table_find(m,o+4,keys.id[key],cell)==ReadStatus::Ok?cell_value(m,cell):Value{};
    };
    timeline(m,o,pose.frame,pose.frames);
    if(!pose.frame||pose.frame>pose.frames)return 0;
    const bool tagged=start.matches(o,cookie,pose);
    unsigned kind=tagged?start.kind:0;
    // f_ProjectileHitGeneral moves the explosion into a different FX
    // slot. Require the live impact selector, matching projectile property,
    // and a real nested animation. Do not classify normal impacts as bombs.
    const bool impact=kind==ImpactKind||(!tagged&&pose.frame==54&&
        (pose.frames==227||pose.frames==230||pose.frames==249));
    if(impact){
        if(!(enabled&(ExplosionBit|ImpactBit)))return 0;
        const auto selector=displayed(m,o,keys.id[12]);
        uint16_t step=0,total=0;timeline(m,selector,step,total);
        int32_t type=0;
        if(!step||step>total||!integer(own(15),type)||type!=step)return 0;
        if(!tagged&&(pose.frames!=249||total!=81))return 0;
        selected_timeline(m,selector,keys.id[12],pose);
        // These hit timelines use the same nested burst, or the longer
        // unnamed explosion. Frame numbers here select a type, never time.
        const bool blast=(tagged&&start.burst==step&&pose.inner_frames>1)||
             ((step==6||step==17||step==22||step==74||step==77||step==78)&&pose.inner_frames==16)
             ||(step==80&&pose.inner_frames==47);
        kind=blast?ExplosionBit:ImpactBit;
    }
    int32_t flag=0;
    const auto splash=own(25);
    // MAIN also tags every f_InitSplashChild. This path works when an
    // argument is dynamic or the method result was unavailable.
    const bool marked=integer(splash,flag)&&flag;
    if(marked&&(!kind||kind==SplashBit))kind=SplashBit;
    // A call can discard the result. Require both a matching root and an
    // independently measured subclip before identifying such an effect.
    if(!kind&&!tagged&&(pose.frames==227||pose.frames==230||pose.frames==249)){
        const auto frame=pose.frame;
        if(frame==148||frame==201||frame==202||frame==128||frame==129||frame==190||frame==3||frame==131){
            const auto body=displayed(m,o,keys.id[12]);
            uint16_t k=0,n=0;timeline(m,body,k,n);
            if(k&&k<=n){
                if(frame==148&&n==16){
                    if(k>=12)return 0;
                    uint16_t inner=0,total=0;
                    timeline(m,displayed(m,body,keys.id[12]),inner,total);
                    if(total==9&&inner<=total)kind=TrailBit;
                }
                if((frame==201&&n==26)||(frame==202&&n==16)||(frame==128&&n==22)||(frame==129&&n==31)||(frame==131&&n==45))
                    kind=ExplosionBit;
                const auto bound=displayed(m,body,keys.id[12]);
                if(frame==190&&n==33&&bound)kind=JumpBit;
                if(frame==3&&n==68&&!bound)kind=AuraBit;
            }
        }
        if(!kind&&(frame==130||frame==131||(frame>=4&&frame<=12)||frame==223)){
            uint16_t k=0,n=0;
            if(unique_animation(m,o,k,n)){
                if(frame==130||frame==131){
                    if(n==(frame==130?47:45))kind=ExplosionBit;
                }else if(n==(frame==12?61:27))kind=DustBit;
            }
        }
    }
    // General FX are confined to the existing, bounded fxN pool. A
    // discarded return may leave no label. Resolve that frame against the
    // exact captured PAK later, never by stale item_type or damage fields.
    if(!kind && pose.frame>2 && (!start.object || start.cookie==cookie)){
        if(!tagged&&(pose.frames==227||pose.frames==230||pose.frames==249)&&
            (pose.frame==24||pose.frame==26||(pose.frame>=27&&pose.frame<=29)))kind=ImpactBit;
        else kind=OtherFxBit;
    }
    if(!(kind&enabled))return 0;
    // A shadowed projectile can itself carry splashattack (e.g. type
    // 70). Never reclassify it as an area when shot capture is off.
    const auto shadow=own(14);
    if(shadow.status==ReadStatus::Ok&&is_clip(shadow.type)&&shadow.object)return 0;
    s.body=displayed(m,o,keys.id[12]);
    const auto impact_frame=pose.inner_frame,impact_total=pose.inner_frames;
    pose=motion(m,o,s.body);
    if(impact){pose.inner_frame=impact_frame;pose.inner_frames=impact_total;}
    if(s.body){
        if(displayed(m,s.body,keys.id[13])||!pose.body_frame||pose.body_frame>pose.body_frames)return 0;
        s.token=s.body;
        if(!impact&&(kind==OtherFxBit||kind==ImpactBit||kind==AuraBit||kind==JumpBit||kind==TrailBit||pose.body_frames==2)){
            auto child=displayed(m,s.body,keys.id[12]);
            timeline(m,child,pose.inner_frame,pose.inner_frames);
            if(pose.inner_frames<2||pose.inner_frame>pose.inner_frames)pose.inner_frame=pose.inner_frames=0;
            if(!pose.inner_frame)anonymous_inner(m,s.body,pose);
            if(kind==JumpBit&&child&&pose.inner_frames==24&&pose.inner_frame>=22){
                Addr content=0;
                if(m.read(child+0xc8,content)&&!content)return 0;
            }
        }
        if(kind==TrailBit&&(!pose.inner_frame||(pose.body_frames==16&&pose.body_frame>=12)))return 0;
    }else{
        const bool broad=kind==ImpactBit||kind==OtherFxBit;
        s.token=unique_animation(m,o,pose.child_frame,pose.child_frames,false,broad);
        if(!s.token&&broad&&tagged)s.token=o; // static root or layered FX
        if(!s.token)return 0;
    }
    // Expired clips frequently stay parked at an empty final frame until
    // their pool slot is reused. Keep any terminal pose with display content.
    Addr end_clip=0;
    if(pose.child_frames>1&&pose.child_frame==pose.child_frames)end_clip=s.token;
    if(pose.body_frames>1&&pose.body_frame==pose.body_frames&&!pose.inner_frame)end_clip=s.body;
    if(pose.inner_frames>1&&pose.inner_frame==pose.inner_frames){
        end_clip=displayed(m,s.body,keys.id[12]);
        if(!end_clip){uint16_t f=0,n=0;end_clip=unique_animation(m,s.body,f,n);}
    }
    if(end_clip&&end_clip<=UINT32_MAX-0xc8){
        Addr content=0;
        if(m.read(end_clip+0xc8,content)&&!content)return 0;
    }
    s.values[0]=own(0);s.values[1]=own(1);
    int32_t pos=0;
    if(!integer(s.values[0],pos)||!integer(s.values[1],pos))return 0;
    if(kind==AuraBit||kind==JumpBit)s.values[2]=own(26);
    if(kind==JumpBit)s.values[3]=own(7);
    if(kind==SplashBit){
        s.values[3]=own(7);s.values[4]=splash;
        // Avoid recycled chain metadata on unrelated visual effects.
        if(marked)for(unsigned i=5;i<EffectCount;++i)s.values[i]=own(EffectKeys[i]);
    }
    label=tagged?start.label:0;
    s.variant=-65537-int32_t(pose.frame)-int32_t(kind)*65536;
    return kind;
}
struct WorldLife {
    uint64_t tick=0,uid=0;
    Addr object=0,token=0;
    uint32_t cookie=0;
    int32_t variant=0;
    // A check can precede the first end-of-tick snapshot of this flight.
    bool provisional=false;
    bool same(uint64_t t,Addr o,const WorldSample& sample,uint32_t c)const{
        return uid&&(tick+1==t||(provisional&&tick==t))&&object==o&&sample.token==token&&cookie==c&&sample.variant==variant;
    }
};
}

