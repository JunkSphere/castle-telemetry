static __declspec(noinline) void observe_text(Context& c,Addr a,const DrawBase& b,const DrawNode& node,unsigned index,const char* tree){
    if((node.flags&DrawClip)||!(node.flags&DrawVisible))return;
    const bool native=b.type==0x40000u;
    if(!b.name&&!native)return;
    // Resolve names even during table discovery. Omit the whole row when
    // player_names is disabled, including any AS copy of the same tag.
    if(!config.player_names){
        char name[64]{};
        if(!b.name||!name_at(c,b.name,name,sizeof(name))||gamer_tag_field(name))return;
    }
    const auto text=direct_value(a,c.names[text_key]),id=direct_value(a,c.names[ntext_key]);
    if(!native&&text.status!=ReadStatus::Ok&&id.status!=ReadStatus::Ok)return;
    auto row=event(Kind::DisplayText,&c);row.index=index;strcpy(row.name,tree);
    auto& sample=*new (&row.display_text) DisplaySample{};
    sample.text=capture(c,text);sample.id=capture(c,id);
    read_native_text(memory,a,b.type,image_base,sample.native);
    publish(row);
}
// Included in observer.cpp after observe_world. Each page belongs to one
// context and tick. Every sample is read in phase with the entity snapshot.
static void observe_placements(Context& c,Addr world,Addr holder,Addr loader,uint32_t& flags,bool map=false) {
    if(!config.scenery || !world)return;
    auto page=event(Kind::DisplayPage,&c);
    auto started=qpc();
    const uint64_t budget=qpc_frequency*config.placement_budget_us/1000000;
    auto timed_out=[&]{if(!budget||qpc()-started<budget)return false;placement_timeouts.fetch_add(1,std::memory_order_relaxed);return true;};
    auto skip=[&](Addr,uint16_t name,bool direct){
        if(map||!direct)return false;
        if(name && c.tables->pools[name])return true;
        // Full motion captures retain the actual actor branch. Studio keys it
        // by allocation and depth, so it replaces the pose atlas exactly once.
        if(name && !config.motion) {
            for(unsigned i=0;i<config.max_players;++i)if(c.names[player_keys[i]]==name)return true;
            for(unsigned i=0;i<config.max_enemies;++i)if(c.names[enemy_keys[i]]==name)return true;
        }
        return false;
    };
    auto emit=[&](const DrawNode& item){
        if(page.count==DrawPage){
            if(!publish(page))return false;
            page.index+=page.count;page.count=0;
        }
        page.draw[page.count++]=item;
        return true;
    };
    const Addr level=level_source(memory,world,holder,loader);
    auto sample=[&](Addr current,const DrawBase& b,const DrawNode& n,unsigned index){
        if(config.screens)observe_text(c,current,b,n,index,"display_tree");
    };
    page.flags=walk_sampled(memory,world,level,skip,timed_out,emit,sample)|DrawEnd;
    if(!publish(page)||(page.flags&DrawPartial))flags|=1024;
}


// Screen-space siblings (HUD, menus and overlays) have their own coordinate
// system and local symbol IDs. Keep them separate from the level dictionary.
static __declspec(noinline) void observe_screen(Context& c,Addr exclude,uint32_t& flags){
    auto page=event(Kind::ScreenPage,&c);
    const auto start=qpc(),budget=qpc_frequency*config.placement_budget_us/1000000;
    auto skip=[&](Addr a,uint16_t,bool){return a==exclude;};
    auto emit=[&](const DrawNode& n){
        if(page.count==DrawPage){
            if(!publish(page))return false;
            page.index+=page.count;page.count=0;
        }
        page.draw[page.count++]=n;return true;
    };
    auto field=[&](Addr a,const DrawBase& b,const DrawNode& n,unsigned index){observe_text(c,a,b,n,index,"screen_tree");};
    page.flags=walk_sampled(memory,c.root,c.root,skip,[&]{if(!budget||qpc()-start<budget)return false;placement_timeouts.fetch_add(1,std::memory_order_relaxed);return true;},emit,field)|DrawEnd;
    if(!publish(page)||(page.flags&DrawPartial))flags|=2048;
}
// Collision inputs are collected at dispatch. A projectile can disappear
// during this check and never reach the subsequent world snapshot.
static __declspec(noinline) void check_geometry(Context& c,Event& e){
    const bool fire=!strcmp(e.name,"f_FireBurnHit"),shot=!strcmp(e.name,"f_ProjectileHit");
    if(!fire&&!shot&&strcmp(e.name,"f_ExplosionCheckHit")&&strcmp(e.name,"f_StompCheckHit")&&strcmp(e.name,"f_MagicExplosionCheckHit"))return;
    const Addr o=e.values[0].object;
    auto field=[&](unsigned key){return capture(c,member(memory,o,c.names[key]));};
    e.measured=true;e.values[12]=field(x_key);e.values[13]=field(y_key);e.values[14]=field(geyser_key);
    e.values[15]=field(range_x_key);e.values[11]=field(range_y_key);e.values[10]=field(height_key);e.values[9]=field(magic_type_key);
    const auto owner=hit_member(memory,o,c.names[owner_key]);
    e.values[8]=capture(c,owner_member(memory,owner,c.names[human_key]));
    e.values[7]=capture(c,hit_member(memory,c.root,c.names[friendly_key]));
    if(shot){
        // f_ProjectileHit may loop over both enemies and players. Capture
        // the shooter-side conditions now, before a pool slot can be reused.
        if(e.count==1)e.values[1]=capture(c,owner);
        for(unsigned i=0;i<ShotGateKeyCount;++i){
            const auto id=c.names[shot_keys[i]];
            e.values[3+i]=capture(c,i==3?hit_member(memory,o,id):owner_member(memory,owner,id));
        }
    }
    const Addr body=displayed(memory,o,c.names[world_keys[12]]);
    e.pose=motion(memory,o,body);
    if(!shot&&!fire)return;
    const Addr part=shot?o:displayed(memory,o,c.names[zone_key]);
    if(!part||part>UINT32_MAX-0x140||!is_clip(object_value(memory,part).type))return;
    uint16_t symbol=0;if(!read(part+0xb0,symbol))return;e.cookie=symbol;
    auto page=event(Kind::AttackPage,&c);page.call=e.call;
    auto emit=[&](const DrawNode& n){
        if(page.count==DrawPage){
            if(!publish(page))return false;
            page.index+=page.count;page.count=0;
        }
        page.draw[page.count++]=n;return true;
    };
    auto stamp=qpc();
    page.flags=walk_level(memory,part,part,[](Addr,uint16_t,bool){return false;},[&]{return qpc()-stamp>qpc_frequency/1000;},emit)|DrawEnd;
    publish(page);
}
