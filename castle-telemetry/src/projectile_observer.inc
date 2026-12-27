// The projectile is argument zero, never the actor being tested. Match the
// same pooled flight as the world snapshot, including on its first tick.
static void begin_projectile_check(Context& c,const Event& e){
    auto& t=*c.tables;
    if(!t.depth||t.depth>TraceDepth||!c.game||!e.count||!is_clip(e.values[0].type))return;
    const Addr shot=e.values[0].object;
    if(shot<0x10000||shot>UINT32_MAX-0x140)return;
    auto& s=t.contacts[t.depth-1];
    s={};
    if(!read(shot+0xe8,s.cookie))return;
    s.phase=ContactPhase::Checking;s.call=e.call;s.tick=c.tick;s.shot=shot;s.stamp=e.qpc;
    auto& pos=s.row.projectile;
    pos.x=movement_number(direct_value(shot,c.names[x_key]));
    pos.y=movement_number(direct_value(shot,c.names[y_key]));
    pos.h=movement_number(direct_value(shot,c.names[height_key]));
    pos.body_y=e.pose.body.valid?e.pose.body.ty:movement_number(direct_value(shot,c.names[world_keys[6]]));
    const auto pool=health_pool(c,shot);
    if(pool<=MaxAnimals||pool>MaxAnimals+MaxEffects)return;
    WorldKeys keys;
    for(unsigned i=0;i<WorldKeyCount;++i)keys.id[i]=c.names[world_keys[i]];
    WorldSample sample;uint32_t token=0;
    if(!sample_projectile(memory,shot,keys,sample)||!read(sample.token+0xe8,token))return;
    auto& life=t.lives[pool];
    if(!life.same(c.tick,shot,sample,token))
        life={c.tick,next_uid.fetch_add(1),shot,sample.token,token,sample.variant,true};
    else if(life.provisional)life.tick=c.tick;
    s.pool=pool;s.row.projectile_uid=life.uid;
}
static bool current_shot(Context& c,const ProjectileCheck& s){
    uint32_t now=0;
    if(s.tick!=c.tick||!read(s.shot+0xe8,now)||now!=s.cookie)return false;
    // A fresh f_FX checkout clears the slot even when addresses are recycled.
    if(!s.pool)return true;
    const auto& life=c.tables->lives[s.pool];
    return life.uid==s.row.projectile_uid&&life.object==s.shot&&
           displayed(memory,s.shot,c.names[world_keys[12]])==life.token&&
           read(life.token+0xe8,now)&&now==life.cookie;
}
static void emit_contact(Context& c,const ProjectileCheck& s){
    if(s.tick!=c.tick)return;
    auto e=event(Kind::ProjectileContact,&c);
    e.parent_call=s.call;e.qpc=s.stamp;
    new(&e.contact) ProjectileContact(s.row);
    publish(e);
}
static uint64_t contact_actor(Context& c,Addr actor){
    uint32_t cookie=0;
    if(actor<0x10000||actor>UINT32_MAX-0x140||!read(actor+0xe8,cookie))return 0;
    return moving_actor(c,actor,cookie);
}
static void contact_recipient(Context& c,ProjectileCheck& s,Addr actor,ContactEvidence evidence){
    s.cleared=false;s.target=0;
    const auto uid=contact_actor(c,actor);
    if(!uid||!current_shot(c,s))return;
    auto& row=s.row;
    if(row.ordinal>=ProjectileContactLimit){
        if(row.omitted<UINT32_MAX)++row.omitted;
        return;
    }
    if(row.ordinal)emit_contact(c,s);
    ++row.ordinal;s.target=actor;s.stamp=qpc();
    row.target_uid=uid;row.evidence=evidence;
    auto get=[&](Addr o,unsigned k){return movement_number(direct_value(o,c.names[k]));};
    row.target={get(actor,x_key),get(actor,y_key),get(actor,world_keys[6]),get(actor,height_key)};
    const auto zone=member(memory,actor,c.names[zone_key]);
    const Addr area=zone.status==ReadStatus::Ok&&is_object(zone.type)?zone.object:0;
    row.zone_x=get(area,x_key);
    row.target_w=get(area,width_key);
    if(!std::isfinite(row.target_w))row.target_w=get(actor,width_key);
}
// Only accept a write performed directly in this check. Verify both the
// proposed value and the stored field after returning from the original setter.
static void watch_projectile_victim(Context& c,void* self,uint32_t name,const RawValue* input){
    auto& t=*c.tables;
    const auto depth=t.depth;
    auto& s=t.contacts[depth-1];
    const auto call=s.call;
    RawValue raw{};bool valid=false;
    {ObserveScope saved;valid=input&&read(Addr(uintptr_t(input)),raw);}
    original_set(self,name,input);
    ObserveScope saved;
    if(!enabled.load(std::memory_order_relaxed)||t.depth!=depth||s.call!=call||
       s.phase!=ContactPhase::Checking||!current_shot(c,s))return;
    s.target=0;s.cleared=false;
    if(!valid)return;
    const auto stored=direct_value(s.shot,uint16_t(name));
    if(stored.status==ReadStatus::Fault||stored.status==ReadStatus::Unsupported)return;
    if(stored.type==Undefined){
        s.cleared=raw.type==Undefined;
    }else if(is_clip(stored.type)&&is_clip(raw.type)&&stored.object==raw.object){
        contact_recipient(c,s,stored.object,ContactEvidence::Victim);
    }
}
static bool current_victim(Context& c,const ProjectileCheck& s){
    if(!s.target||!current_shot(c,s)||contact_actor(c,s.target)!=s.row.target_uid)return false;
    const auto victim=direct_value(s.shot,c.names[hit_keys[9]]);
    return victim.status==ReadStatus::Ok&&is_clip(victim.type)&&victim.object==s.target;
}
static void projectile_dispatch(Context& c){
    auto& t=*c.tables;
    if(!t.depth||t.depth>TraceDepth)return;
    const auto& d=t.dispatch[t.depth-1];
    auto& sibling=t.contacts[t.depth-1];
    // The profiled caller invokes shot.hit_function(shot) immediately
    // AFTER f_ProjectileHit returns. Never carry a victim past another call.
    if(sibling.phase==ContactPhase::Waiting){
        if(d.name&&d.name==c.names[world_keys[22]]&&d.argc==1&&d.receiver==sibling.shot&&
           health_arg(d,0)==sibling.shot&&current_victim(c,sibling))
            sibling.phase=ContactPhase::Handling;
        else {emit_contact(c,sibling);sibling.phase=ContactPhase::Idle;}
    }
    if(t.depth<2||!d.name||!d.argc)return;
    auto& s=t.contacts[t.depth-2];
    if(s.phase!=ContactPhase::Handling&&s.phase!=ContactPhase::Checking)return;
    if(s.phase==ContactPhase::Handling&&d.name==c.names[damage_key]&&
       health_arg(d,0)==s.target&&current_victim(c,s)){
        if(s.row.evidence==ContactEvidence::Victim)s.row.evidence=ContactEvidence::DamageCall;
        return;
    }
    if(d.name!=c.names[stop_key])return;
    Addr ptr=0;RawValue value{};char label[32]{};
    if(!read(d.arg,ptr)||!read(ptr,value)||value.type!=String||value.payload>UINT16_MAX||
       !name_at(c,uint16_t(value.payload),label,sizeof(label)))return;
    if(s.phase==ContactPhase::Checking&&s.cleared){
        if(!strcmp(label,"blocked"))contact_recipient(c,s,d.receiver,ContactEvidence::Blocked);
        else if(!strcmp(label,"block1"))contact_recipient(c,s,d.receiver,ContactEvidence::Block1);
    }else if(s.phase==ContactPhase::Handling&&d.receiver==s.target&&
             !strcmp(label,"stun")&&current_victim(c,s))s.row.evidence=ContactEvidence::Stun;
}
static void end_projectile_dispatch(Context& c,bool succeeded){
    auto& t=*c.tables;
    if(!t.depth||t.depth>TraceDepth)return;
    // The parent returned without a sibling. The next invocation at that
    // depth cannot claim its victim, even if it uses the same slot.
    if(t.depth<TraceDepth){
        auto& child=t.contacts[t.depth];
        if(child.phase==ContactPhase::Waiting){emit_contact(c,child);child.phase=ContactPhase::Idle;}
    }
    auto& s=t.contacts[t.depth-1];
    if(s.phase==ContactPhase::Checking&&succeeded&&t.depth>1&&current_victim(c,s)){
        s.phase=ContactPhase::Waiting;
    }else if(s.phase==ContactPhase::Checking||s.phase==ContactPhase::Handling){
        emit_contact(c,s);s.phase=ContactPhase::Idle;
    }
}
