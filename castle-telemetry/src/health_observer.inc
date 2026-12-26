// Read active dispatch arguments and ordinary stored fields only. No game
// method is called, and no game-owned pointer is sent to the log writer.
static Addr health_arg(const Dispatch& d,unsigned i){
    Addr ptr=0;RawValue arg{};
    if(i>=d.argc||!d.arg||d.arg>UINT32_MAX-i*4||!read(d.arg+i*4,ptr)||!read(ptr,arg)
        ||!is_clip(arg.type)||arg.object<0x10000||arg.object>UINT32_MAX-0x140)return 0;
    return arg.object;
}
static PotionCounts potion_counts(Context& c,Addr actor){
    auto stock=health_count(direct_value(actor,c.names[stock_key]));
    auto used=direct_value(actor,c.names[uses_key]);
    if(used.status==ReadStatus::Missing&&c.names[uses_key]){
        const auto stats=direct_value(actor,c.names[stats_key]);
        if(stats.status==ReadStatus::Ok&&stats.object)used=direct_value(stats.object,c.names[uses_key]);
    }
    return {stock,health_count(used)};
}
static void begin_potion_scope(Context& c,uint8_t mode){
    auto& t=*c.tables;
    if(!t.depth||t.depth>TraceDepth)return;
    auto& scope=t.potions[t.depth-1];scope={};
    if(!frame_for(&c)||!c.names[stock_key])return;
    const Addr actor=health_arg(t.dispatch[t.depth-1],0);
    uint32_t cookie=0;
    if(!actor||!read(actor+0xe8,cookie))return;
    auto counts=potion_counts(c,actor);
    if(counts.stock<1)return;
    if(auto* life=identity(c,actor,cookie))
        scope={life->uid,c.tick,counts,mode==AutoPot?HealthCause::Automatic:HealthCause::Manual};
}
static uint8_t health_slot(Context& c,Addr actor){
    const auto player=health_count(direct_value(actor,c.names[appearance_keys[10]]));
    const auto role=direct_value(actor,c.names[appearance_keys[7]]);
    int32_t npc=0;
    if(role.status!=ReadStatus::Missing&&(!integer(role,npc)||npc))return 0;
    Addr world=c.root;
    for(unsigned i=0;i<config.path_count&&world;++i)world=member(memory,world,c.names[path_keys[i]]).object;
    if(!world)return 0;
    uint8_t slot=0;
    for(unsigned i=0;i<HumanSlots;++i){
        const auto v=member(memory,world,c.names[player_keys[i]]);
        if(v.status==ReadStatus::Fault)return 0;
        if(v.object!=actor)continue;
        if(slot||!is_clip(v.type)||(player>0&&player!=int32_t(i+1)))return 0;
        slot=uint8_t(i+1);
    }
    return slot;
}
static unsigned health_pool(Context& c,Addr object){
    uint16_t key=0;
    return object&&object<=UINT32_MAX-0x140&&read(object+0xb2,key)?c.tables->pools[key]:0;
}
// Pooled pickups and animals have their own entity UIDs. Do not invent an
// actor ID for a clip that has not been sampled or has just been recycled.
static uint64_t health_world_uid(Context& c,unsigned pool,Addr object,int32_t variant){
    if(!pool||pool>MaxAnimals+MaxEffects||variant<=0)return 0;
    const auto& life=c.tables->lives[pool];
    uint32_t cookie=0;
    if(!life.uid||life.object!=object||life.variant!=variant||c.tick<life.tick||c.tick-life.tick>1||
       !life.token||life.token>UINT32_MAX-0x140||!read(life.token+0xe8,cookie)||cookie!=life.cookie)return 0;
    // A pooled FX can swap bodies without freeing the previous one.
    if(pool>MaxAnimals&&displayed(memory,object,c.names[world_keys[12]])!=life.token)return 0;
    return life.uid;
}
static uint64_t animal_uid(Context& c,Addr animal){
    const auto pool=health_pool(c,animal);
    if(!pool||pool>MaxAnimals)return 0;
    return health_world_uid(c,pool,animal,health_count(direct_value(animal,c.names[world_keys[2]])));
}
static void mark_delivery(Context& c,FxStart& fx){
    const auto& t=*c.tables;
    if(t.depth<2||t.depth>TraceDepth)return;
    // Follow only the immediate item-spawn chain. Another enclosing update
    // is insufficient evidence that an animal delivered this specific item.
    for(unsigned depth=t.depth-1,n=0;depth&&n<4;++n){
        const auto& d=t.dispatch[--depth];
        char name[64]{};
        if(!name_at(c,d.name,name,sizeof(name)))return;
        if(!strcmp(name,"f_ItemSpawn"))continue;
        if(!strcmp(name,"f_AnimalGrabFruit")||!strcmp(name,"f_AnimalGrabSecretItem")||!strcmp(name,"f_WhaleTimer")){
            fx.animal_delivery=true;
            fx.delivery_uid=animal_uid(c,health_arg(d,0));
        }
        return;
    }
}
static void begin_health(Context& c,HealthEvent& h,const Event& enter){
    auto& t=*c.tables;
    const auto actor=enter.values[0].object;
    h.uid=enter.values[0].uid;h.slot=health_slot(c,actor);
    h.hp_before=health_number(enter.values[12]);
    h.before=potion_counts(c,actor);
    if(h.damage){
        h.source_uid=enter.values[13].uid;
        if(h.source_uid)h.cause=HealthCause::Attack;
        return;
    }
    if(t.depth<2||t.depth>TraceDepth)return;
    const auto parent=t.depth-2;
    const auto& d=t.dispatch[parent];
    const auto code=t.evidence[d.name];
    if(code==ManualPot||code==AutoPot){
        t.potions[parent].match(h,c.tick);
        // Even an unreadable nested spend makes earlier stock ambiguous.
        // Never count it a second time in an enclosing player update.
        for(unsigned i=0;i<parent;++i)
            if(t.potions[i].uid==h.uid)t.potions[i].uid=0;
        return;
    }
    char name[64]{};
    if(!name_at(c,d.name,name,sizeof(name)))return;
    const Addr zone=health_arg(d,0);
    Addr item=0;
    if(!strcmp(name,"f_CoachGrabBite")){
        h.cause=HealthCause::Other;
        return;
    }
    if(!strcmp(name,"f_TrollPetTimer")){
        if(zone&&direct_value(zone,c.names[owner_key]).object==actor){
            h.cause=HealthCause::Other;h.source_uid=animal_uid(c,zone);
        }
        return;
    }
    if(!strcmp(name,"f_GetPickup")){
        const Addr second=health_arg(d,1);
        if(zone==actor)item=second;
        else if(second==actor)item=zone;
    }else if(!strcmp(name,"f_PickupItem")){
        if(zone==actor)item=direct_value(actor,c.names[pickup_key]).object;
        else if(direct_value(zone,c.names[player_ref_key]).object==actor)item=zone;
    }
    if(!item||item==actor)return;
    const auto type=health_count(direct_value(item,c.names[world_keys[3]]));
    if(type<=0)return;
    const auto pool=health_pool(c,item);
    if(pool>MaxAnimals&&pool<=MaxAnimals+MaxEffects){
        const auto& fx=t.effects[pool-MaxAnimals];
        if(!fx.item_matches(memory,item))return;
        pickup_health(h,type,health_world_uid(c,pool,item,type),fx.animal_delivery,fx.delivery_uid);
    }else if(!pool){
        pickup_health(h,type,0,false,0);
    }
}
