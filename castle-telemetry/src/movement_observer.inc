// Observe the existing MoveChar dispatches. Read stored fields directly
// and copy the speed before the VM can reuse its argument temporaries.
static MovementPosition movement_position(Context& c,Addr actor){
    auto get=[&](unsigned key){return movement_number(direct_value(actor,c.names[key]));};
    return {get(x_key),get(y_key),get(world_keys[6])}; // body_y
}
static uint64_t moving_actor(Context& c,Addr actor,uint32_t cookie){
    int32_t active=0;
    if(!integer(direct_value(actor,c.names[active_key]),active)||!active)return 0;
    return movement_uid(c.tables->identities.find(actor),actor,cookie,c.tick);
}
static bool begin_movement(Context& c,uint8_t code){
    auto& t=*c.tables;
    auto& trace=t.movement;
    const bool request=code==MoveH||code==MoveV;
    if(!t.depth||!c.game||!frame_for(&c))return false;
    if(t.depth>TraceDepth){if(request)trace.omit();return false;}
    const auto& d=t.dispatch[t.depth-1];
    if(request){
        auto* row=trace.enter(code==MoveH,t.depth);
        if(!row)return false;
        auto& scope=trace.scope();
        Addr ptr=0;RawValue speed{};
        if(d.argc>=2&&d.arg&&d.arg<=UINT32_MAX-4&&read(d.arg+4,ptr)&&read(ptr,speed))
            row->speed=movement_number(from_raw(speed));
        const Addr actor=health_arg(d,0);
        if(actor&&read(actor+0xe8,scope.cookie)){
            row->start=movement_position(c,actor);
            row->uid=moving_actor(c,actor,scope.cookie);
            if(row->uid)scope.actor=actor;
        }
        return true;
    }
    if(!trace.current||!trace.scope().actor)return false;
    const auto& scope=trace.scope();
    const bool horizontal=trace.row().horizontal;
    // A surface handler may query several edges. Keep only an unambiguous
    // index from a direct child of the matching actor's plain-ground handler.
    if(code==BspIndex){
        if(t.depth!=scope.depth+2)return false;
        const auto& parent=t.dispatch[t.depth-2];
        return t.evidence[parent.name]==(horizontal?GroundH:GroundV)&&health_arg(parent,0)==scope.actor;
    }
    if(t.depth!=scope.depth+1)return false;
    if(code==(horizontal?ScreenX:ScreenY))return true;
    return (code==(horizontal?WallH:WallV)||code==(horizontal?SafeX:SafeY))&&health_arg(d,0)==scope.actor;
}
static void end_movement(Context& c,uint8_t code,void* result){
    auto& trace=c.tables->movement;
    if(!trace.current)return; // A new tick or context generation cleared the stack.
    auto& row=trace.row();
    const auto& scope=trace.scope();
    RawValue raw{};
    const auto v=result&&read(Addr(uintptr_t(result)),raw)?from_raw(raw):Value{};
    switch(code){
    case WallH:case WallV:movement_check(row.wall,v);break;
    case ScreenX:case ScreenY:movement_check(row.on_screen,v);break;
    case SafeX:case SafeY:movement_check(row.screen_limit,v);break;
    case BspIndex:movement_index(row,v);break;
    case MoveH:case MoveV:{
        if(scope.depth!=c.tables->depth)return;
        uint32_t now=0;
        if(scope.actor&&read(scope.actor+0xe8,now)&&now==scope.cookie&&moving_actor(c,scope.actor,now)==row.uid){
            row.end=movement_position(c,scope.actor);
            row.returned=movement_bool(v);
        }else{
            row.wall=row.on_screen=row.screen_limit=MoveTest::Missing;
            row.bsp_index=-1;
        }
        trace.leave();
        break;
    }
    }
}
