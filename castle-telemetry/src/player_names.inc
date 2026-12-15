// Take copies on the VM thread, without asking the game to resolve a name.
static HudIdentity observed_hud(Context& c,unsigned slot){
    auto get=[&](Addr a,unsigned k){return member(memory,a,c.names[k]);};
    return read_hud(slot,get(c.root,tag_keys.hud[slot-1]).object,tag_keys,active_key,get);
}
static __declspec(noinline) bool publish_player_name(Context& c,unsigned slot,unsigned port,Value val,const char* source,bool field){
    if(!slot||slot>HumanSlots||val.status!=ReadStatus::Ok||val.type!=String||!(val.bits&65535))return false;
    uint32_t count=0;Addr array=0,str=0;const unsigned id=val.bits&65535;
    if(!read(c.table+0x14,count)||count>65535||id>=count||!read(c.table+0x1c,array)||!array||
       !read(array+id*4,str)||!str)return false;
    auto e=event(Kind::PlayerName,&c);
    e.flags=uint32_t(ct_safe_string(str,e.intern,AttrTextSize));
    if(!e.flags||!usable_player_text(e.intern,field))return false;
    e.index=slot;e.count=port;strcpy(e.name,source);
    return publish(e);
}
static __declspec(noinline) void observe_player_names(Context& c,Addr loader){
    auto get=[&](Addr a,unsigned k){return member(memory,a,c.names[k]);};
    const auto select=get(loader,tag_keys.select).object;
    for(unsigned i=0;i<HumanSlots;++i){
        const auto h=observed_hud(c,i+1);
        const auto overlay=select?get(select,tag_keys.overlay[i]).object:0;
        if(overlay){
            // lobby.f_LobbySelectedChar places the tag inside a named child.
            auto stuff=get(overlay,tag_keys.stuff).object;
            auto clip=get(stuff,tag_keys.tag).object;
            auto field=get(clip,tag_keys.tag).object;
            if(field&&publish_player_name(c,i+1,h.active?h.port:0,direct_value(field,c.names[text_key]),"lobby_field",true))continue;
        }
        if(!h.valid||!h.active)continue;
        // MAIN sprite 280 frame 5 keeps the original string on the HUD
        // even when its EditText child has no readable script property.
        if(publish_player_name(c,i+1,h.port,direct_value(h.hud,c.names[tag_keys.tag]),"hud",true))continue;
        auto stats=get(h.hud,tag_keys.stats).object;
        auto stuff=get(stats,tag_keys.stuff).object;
        auto field=get(stuff,tag_keys.tag).object;
        if(field)publish_player_name(c,i+1,h.port,direct_value(field,c.names[text_key]),"hud_field",true);
    }
}
static __declspec(noinline) void player_return(Context& c,int index,bool local,void* result){
    RawValue raw{};
    if(!result||!read(Addr(uintptr_t(result)),raw)||raw.type!=String)return;
    unsigned port=local?unsigned(index+1):0;
    const unsigned slot=local?slot_for_port(port,[&](unsigned i){return observed_hud(c,i);}):unsigned(index+1);
    publish_player_name(c,slot,port,from_raw(raw),local?"GetLocalGamerTag":"GetPlayerGamerTag",false);
}
