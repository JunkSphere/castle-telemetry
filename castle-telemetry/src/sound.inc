// Sound has an independent six-argument thiscall dispatch. Do not infer audio
// from attacks or random outcomes. Observe requests, not mixer completion.
static CallMethod original_sound;
static __declspec(noinline) void sound_request(Context& c,const char* op,Addr object,unsigned id,int argc,Addr args,bool music){
    auto e=event(Kind::Sound,&c);
    e.object=object;e.index=id;e.parent_call=c.parent_call;e.flags=frame_for(&c)?0:1;
    strcpy(e.name,op);
    if(args&&argc>0&&argc<=1024){
        for(unsigned i=0;i<2 && i<unsigned(argc);++i)e.values[e.count++]=capture_arg(c,args,i);
    }
    if(!music){
        SoundProperties props{};
        if(object&&object<=UINT32_MAX-0xd0&&read(object+0xc0,props)){
            e.flags|=2;
            if(props.attached){
                e.flags|=4;
                e.values[2]=capture(c,{0,String,props.asset,ReadStatus::Ok});
            }
            e.values[3]=capture(c,{0,Float,props.volume,ReadStatus::Ok});
            e.values[4]=capture(c,{0,Float,props.pan,ReadStatus::Ok});
            e.cookie=uint16_t(props.handle);
        }
    }
    publish(e);
}
static __declspec(noinline) void observe_sound_dispatch(void* self,void* vm,unsigned name,int argc,void* args){
    ObserveScope saved;
    if(const auto op=sound_op(uint16_t(name)))if(auto* c=get_context(Addr(uintptr_t(vm))))
        sound_request(*c,op,Addr(uintptr_t(self)),uint16_t(name),argc,Addr(uintptr_t(args)),false);
}
static void __fastcall hook_sound(void* self,void*,void* vm,uint32_t name,int argc,void* args,void* result,void* abort_flag){
    if(!enabled.load(std::memory_order_relaxed)){original_sound(self,vm,name,argc,args,result,abort_flag);return;}
    HookCount use;
    if(enabled.load())observe_sound_dispatch(self,vm,name,argc,args);
    original_sound(self,vm,name,argc,args,result,abort_flag);
}
