// This path is opt-in. Only inspect the current VM through the same checked
// value types as actor capture. Do not execute getters or walk arbitrary pointers.
static Value direct_value(Addr obj,uint16_t key){
    Addr at=0;
    if(!key||obj<0x10000||obj>UINT32_MAX-0x140)return {};
    const auto status=table_find(memory,obj+4,key,at);
    if(status!=ReadStatus::Ok)return {0,Undefined,0,status};
    return cell_value(memory,at);
}
static __declspec(noinline) void publish_set(Context& c,Addr obj,uint16_t key,uint64_t stamp,
                    uint64_t order,uint64_t call,const Captured& old,const Captured& proposed){
    auto e=event(Kind::VmAssignment,&c);e.object=obj;e.index=key;e.aux=order;e.call=call;e.qpc=stamp;
    name_at(c,key,e.name,sizeof(e.name));
    e.values[0]=old;e.values[1]=proposed;e.values[2]=capture(c,direct_value(obj,key));
    publish(e);
}
static void __fastcall hook_set(void* self,void*,uint32_t name,const RawValue* input){
    if(!config.paranoid||!current_frame||!current_frame->advanced||
       !current_frame->context||!enabled.load(std::memory_order_relaxed)){
        actor_set(self,nullptr,name,input);return;
    }
    HookCount guard;
    Context& c=*current_frame->context;
    const auto obj=Addr(uintptr_t(self));
    const auto key=uint16_t(name);
    const auto tick=c.tick,call=c.parent_call,order=++c.vm_order;
    uint64_t stamp=0;Captured old{},proposed{};
    {ObserveScope guard_state;stamp=qpc();old=capture(c,direct_value(obj,key));
        RawValue r{};if(input&&read(Addr(uintptr_t(input)),r))proposed=capture(c,from_raw(r));
    }
    actor_set(self,nullptr,name,input);
    if(c.tick==tick&&enabled.load(std::memory_order_relaxed)){
        ObserveScope guard_state;publish_set(c,obj,key,stamp,order,call,old,proposed);
    }
}

static __declspec(noinline) void audit_snapshot(Context& c){
    if(!c.root||c.root>UINT32_MAX-0x140)return;
    auto& q=c.tables->audit;q.reset();
    AttrClock clock{qpc(),qpc_frequency/50};
    auto expired=[&]{return AttrClock::expired(&clock);};
    auto page=event(Kind::VmPage,&c);
    auto emit=[&](const DrawNode& n){
        if(page.count==DrawPage){
            if(!publish(page)){q.issues|=AttributeQueue;return false;}
            page.index+=page.count;page.count=0;
        }
        page.draw[page.count++]=n;return true;
    };
    auto collect=[&](Addr a,const DrawBase& b,const DrawNode&,unsigned){if(is_clip(b.type))q.add(a,b.type);};
    q.add(c.root,object_value(memory,c.root).type);
    Addr shared=0;if(read(c.vm+0x5c,shared)&&shared)q.add(shared,object_value(memory,shared).type);
    page.flags=walk_sampled(memory,c.root,c.root,[](Addr,uint16_t,bool){return false;},expired,emit,collect)|DrawEnd;
    if(page.flags&DrawPartial)q.issues|=AttributeProtocol;
    if(!publish(page))q.issues|=AttributeQueue;
    unsigned done=0;uint64_t fields=0;
    auto& scratch=c.tables->scratch;
    while(done<q.used && !(q.issues&(AttributeTime|AttributeQueue))){
        if(expired()){q.issues|=AttributeTime;break;}
        const auto ref=q.queue[done++];
        AttributeScanner scan{memory,scratch,config.attributes,&clock,AttrClock::expired};
        if(ref.type==Array)scan.array(ref.obj,0);
        scan.table(ref.obj+4,0,Own);
        if(is_clip(ref.type))scan.children(ref.obj);
        q.issues|=scan.issues;
        for(unsigned at=0;at<scan.count;){
            auto block=event(Kind::VmFields,&c);block.object=ref.obj;block.cookie=ref.type;
            block.index=at;block.flags=scan.issues;
            while(at<scan.count&&block.count<AttrPerPage){
                const auto& row=scratch.items[at++];
                if(row.source!=Element&&row.source!=Length&&!announce_name(c,row.name,q.issues,false))break;
                if(row.type==String&&!announce_name(c,uint16_t(row.bits),q.issues,true))break;
                if(row.status==uint8_t(ReadStatus::Ok))q.add(row.object,row.type);
                block.fields[block.count++]=row;
            }
            if(!publish(block)||q.issues&AttributeQueue){q.issues|=AttributeQueue;break;}
            fields+=block.count;
        }
    }
    auto summary=event(Kind::VmSummary,&c);summary.object=c.root;summary.index=done;summary.cookie=q.used;
    summary.flags=q.issues;summary.aux=fields;summary.uid=c.vm_order;publish(summary);
}
