// Included by observer.cpp. Never retain VM pointers to samples across the
// original call. Revalidate the selected life and clip ancestry on return.
static void begin_clips(Context& c){
    auto& t=c.tables->clips;
    t.begin(c.tick,0,0,0);
    const bool player=config.clip_player!=0;
    const unsigned slot=player?config.clip_player:config.clip_enemy;
    if((config.clip_player&&config.clip_enemy)||!slot||
       slot>(player?config.max_players:config.max_enemies))return;
    Addr world=c.root;
    for(unsigned i=0;i<config.path_count&&world;i++)world=member(memory,world,c.names[path_keys[i]]).object;
    if(!world)return;
    const auto v=member(memory,world,c.names[player?player_keys[slot-1]:enemy_keys[slot-1]]);
    if(!is_clip(v.type)||!v.object)return;
    const auto* id=c.tables->identities.find(v.object);
    if(!id||!id->actor_tick||id->actor_tick+1!=c.tick||!id->uid)return;
    ClipSample sample{};
    if(!clip_sample(memory,c.vm,v.object,sample)){t.issues|=ClipRead;return;}
    if(sample.cookie!=id->cookie){t.issues|=ClipLife;return;}
    t.begin(c.tick,v.object,id->cookie,id->uid);
}
static bool selected_actor(Context& c,ClipSample& sample){
    auto& t=c.tables->clips;
    if(!t.actor||t.tick!=c.tick)return false;
    const auto* id=c.tables->identities.find(t.actor);
    if(!clip_sample(memory,c.vm,t.actor,sample)){t.issues|=ClipRead;t.actor=0;return false;}
    return t.live(id&&id->cookie==t.cookie?id->uid:0,sample);
}
static __declspec(noinline) ClipSpan start_clip(Context& c,Addr o,ClipSource source,uint16_t key,uint64_t call,
                           int argc=0,Addr args=0){
    auto& t=c.tables->clips;
    if(!c.game||!t.actor||t.tick!=c.tick||!frame_for(&c))return {};
    ObserveScope saved;
    if(!clip_belongs(memory,c.vm,c.root,t.actor,o,t.issues)){
        // A helper dispatched on the root can take the actor as argument
        // zero. Keep this distinct from a dispatch on the clip itself.
        if(source!=ClipSource::Receiver||argc<1||argc>1024||!args)return {};
        Addr a=0;RawValue raw{};
        if(!read(args,a)||!read(a,raw)){t.issues|=ClipRead;return {};}
        if(!is_clip(raw.type)||!clip_belongs(memory,c.vm,c.root,t.actor,raw.object,t.issues))return {};
        o=raw.object;source=ClipSource::Argument;
    }
    ClipSample actor{},sample{};
    if(!selected_actor(c,actor))return {};
    if(!clip_sample(memory,c.vm,o,sample)){t.issues|=ClipRead;return {};}
    auto span=t.open(source,sample,actor.frame,key,call);
    if(span.index&&key){
        auto& row=t.rows[span.index-1];
        clip_vm_sample(memory,c.vm,c.root,t.actor,row);
        if(!name_at(c,key,row.name,sizeof(row.name))){row.name[0]=0;t.issues|=ClipName;}
    }
    return span;
}
static __declspec(noinline) void finish_clip(Context& c,ClipSpan span){
    ObserveScope saved;
    auto& t=c.tables->clips;
    if(!span.index||span.tick!=t.tick)return;
    const auto o=t.rows[span.index-1].before.object;
    ClipSample actor{},sample{};
    bool ok=selected_actor(c,actor)&&clip_belongs(memory,c.vm,c.root,t.actor,o,t.issues)
        &&clip_sample(memory,c.vm,o,sample);
    t.close(span,ok?&sample:nullptr,actor.frame);
}
static void clip_write(Context& c,const Identity& id,uint16_t key,uint64_t order){
    auto& t=c.tables->clips;
    ClipSample actor{};
    if(t.actor!=id.object||t.uid!=id.uid||!selected_actor(c,actor))return;
    auto span=t.open(ClipSource::Write,actor,actor.frame,key,c.parent_call,order);
    if(span.index)clip_vm_sample(memory,c.vm,c.root,t.actor,t.rows[span.index-1]);
    t.close(span,&actor,actor.frame);
}
static __declspec(noinline) void flush_clips(Context& c){
    auto& t=c.tables->clips;
    if(!config.clip_trace||!c.game||!t.tick||t.tick!=c.tick)return;
    if(t.top)t.issues|=ClipUnpaired;
    unsigned first=0;
    do {
        auto e=event(Kind::ClipTrace,&c);
        t.page(e.clips,first);
        e.uid=t.uid;e.flags=t.issues;
        if(!publish(e))t.issues|=ClipQueue;
        first+=e.clips.used;
    }while(first<t.used);
    t.tick=0;
}
