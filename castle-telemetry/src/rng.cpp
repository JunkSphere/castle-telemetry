#include "telemetry.hpp"
#include "rng.hpp"
#include "profile.hpp"
#include "log_sink.hpp"
#include "../third_party/minhook/include/MinHook.h"
#include <intrin.h>
#include <cstdio>
#include <new>

namespace ct {
RngCounters rng_counters;
static uintptr_t rng_base;
static Ring<RngRecord,16384>* rng_queue;
static FILE* rng_file;
static LogSink* rng_sink;
static size_t rng_write(const void* data,size_t size,size_t count) {
    if(rng_sink)return rng_sink->append(2,data,size*count)?count:0;
    return fwrite(data,size,count,rng_file);
}
static std::atomic<uint64_t> next_operation{1},next_checkpoint{1},last_checkpoint_qpc{0};
static std::atomic<bool> have_checkpoint{false};
static std::atomic_flag checkpoint_busy=ATOMIC_FLAG_INIT;
static std::atomic<uint32_t> mutators{0};
static __declspec(thread) unsigned mutation_depth;
struct RandomScope {
    RandomScope* previous=nullptr;RngOrigin origin;RawValue input{};
    uint64_t id=0,stamp=0;Addr vm=0,operand=0,function=0;
    uint64_t sample_before=0;bool sampled=false;
    uint32_t flags=0,index=0,calls=0,mask=0,draws=0,overlap=0;
};
static __declspec(thread) RandomScope* random_scope;
struct alignas(16) Preserve {
    unsigned char fx[512];DWORD last_error;
    Preserve(){_fxsave(fx);last_error=GetLastError();}
    ~Preserve(){SetLastError(last_error);_fxrstor(fx);}
};
struct HookUse {HookUse(){active_hooks.fetch_add(1);}~HookUse(){active_hooks.fetch_sub(1);}};
template<class T>static bool copy(Addr a,T& out) {
    if(a>=0x10000&&uint64_t(a)+sizeof(T)<=0x100000000ull&&ct_safe_read(a,&out,sizeof(T)))return true;
    rng_counters.read_faults.fetch_add(1,std::memory_order_relaxed);return false;
}
static bool index_and_calls(uint32_t& index,uint32_t& calls) {
    bool a=copy(uint32_t(rng_base+kMtIndex),index),b=copy(uint32_t(rng_base+kRngCalls),calls);
    if(a&&index>625)rng_counters.read_faults.fetch_add(1,std::memory_order_relaxed);
    return a&&b&&index<=625;
}
struct Descriptor {uint32_t seed=0,mask=0,next=0,seed_function=0;};
static uint32_t descriptor(Descriptor& d,Addr& address,bool initializing=false) {
    if(!copy(uint32_t(rng_base+kRngObject),address))return RngReadFault;
    if(!address){
        if(initializing){rng_counters.initialization_observations.fetch_add(1,std::memory_order_relaxed);return RngInitializing;}
        rng_counters.descriptor_mismatches.fetch_add(1,std::memory_order_relaxed);return RngDescriptorMismatch;
    }
    if(!copy(address,d))return RngReadFault;
    if(d.next!=rng_base+kMtNext||d.seed_function!=rng_base+kMtSeed) {
        rng_counters.descriptor_mismatches.fetch_add(1,std::memory_order_relaxed);return RngDescriptorMismatch;
    }
    return 0;
}
static uint32_t caller_rva(uintptr_t caller) {
    return caller>=rng_base&&caller<rng_base+kImageSize?uint32_t(caller-rng_base):0xffffffffu;
}
static RngRecord record(RngKind kind,const RngOrigin& origin,uint64_t operation=0,uint64_t stamp=0) {
    RngRecord r;r.kind=kind;r.qpc=stamp?stamp:qpc();r.thread=GetCurrentThreadId();r.context=origin.context;
    r.tick=origin.tick;r.call_id=operation;if(origin.scoped)r.flags|=RngScoped;return r;
}
static bool emit(RngRecord& r) {
    r.seq=rng_counters.records.fetch_add(1,std::memory_order_relaxed)+1;
    if(rng_queue&&rng_queue->push(r))return true;
    rng_counters.dropped.fetch_add(1,std::memory_order_relaxed);return false;
}
static __declspec(noinline) void checkpoint(const RngOrigin& origin,RngCheckpoint reason,bool initializing=false) {
    if(checkpoint_busy.test_and_set(std::memory_order_acquire))return;
    uint64_t stamp=qpc();last_checkpoint_qpc.store(stamp,std::memory_order_relaxed);
    uint32_t index=0,calls=0,after=0,after_calls=0,words[624]{};
    uint32_t overlaps=rng_counters.overlaps.load(std::memory_order_relaxed);
    bool ok=index_and_calls(index,calls)&&copy(uint32_t(rng_base+kMtWords),words)&&index_and_calls(after,after_calls);
    Descriptor d;Addr address=0;uint32_t flags=descriptor(d,address,initializing);
    if(!ok)flags|=RngReadFault;
    if(index!=after||calls!=after_calls||overlaps!=rng_counters.overlaps.load()||mutators.load()>(mutation_depth?1u:0u))flags|=RngConcurrent;
    uint64_t id=next_checkpoint.fetch_add(1);auto head=record(RngKind::State,origin,id,stamp);
    head.qpc=stamp;head.flags|=flags;head.data[0]=index;head.data[1]=calls;head.data[2]=address;
    head.data[3]=d.seed;head.data[4]=d.mask;head.data[5]=uint32_t(reason);head.data[6]=624;
    head.data[7]=caller_rva(d.next);head.data[8]=caller_rva(d.seed_function);
    bool queued=emit(head);
    if(ok)for(unsigned offset=0;offset<624;offset+=19) {
        auto part=record(RngKind::Words,origin,id,stamp);part.flags|=flags;part.data[0]=offset;
        unsigned count=624-offset;if(count>19)count=19;
        for(unsigned i=0;i<count;++i)part.data[i+1]=words[offset+i];
        if(!emit(part))queued=false;
    }
    have_checkpoint.store(ok&&queued&&!(flags&RngConcurrent),std::memory_order_release);
    checkpoint_busy.clear(std::memory_order_release);
}
static void ensure_checkpoint(const RngOrigin& origin,bool periodic=false,bool initializing=false) {
    uint64_t now=qpc(),last=last_checkpoint_qpc.load(std::memory_order_relaxed);
    bool ready=have_checkpoint.load(std::memory_order_acquire);
    if((!ready&&(!last||now-last>=qpc_frequency/4))||(periodic&&now-last>=qpc_frequency))
        checkpoint(origin,ready?RngCheckpoint::Periodic:RngCheckpoint::Initial,initializing);
}
struct Mutation {
    uint32_t overlap=0,index=0,calls=0,flags=0,mask=0,seed=0;Addr descriptor_address=0;
    uint64_t ordinal=0,stamp=0,sample_before=0,sample_after=0;
    RngOrigin origin;bool sampled=false,initializing=false;
};
static void enter_mutation(Mutation& m) {
    if(mutation_depth++==0&&mutators.fetch_add(1)!=0)rng_counters.overlaps.fetch_add(1);
    m.overlap=rng_counters.overlaps.load();
    if(mutators.load()>1)m.flags|=RngConcurrent;
}
static void leave_mutation(Mutation& m) {
    if(m.overlap!=rng_counters.overlaps.load()||mutators.load()>1)m.flags|=RngConcurrent;
    if(--mutation_depth==0)mutators.fetch_sub(1);
}
static void sample_cost(uint64_t cost) {
    rng_counters.samples.fetch_add(1,std::memory_order_relaxed);
    rng_counters.sample_qpc.fetch_add(cost,std::memory_order_relaxed);
    uint64_t previous=rng_counters.sample_max_qpc.load(std::memory_order_relaxed);
    while(cost>previous&&!rng_counters.sample_max_qpc.compare_exchange_weak(previous,cost,std::memory_order_relaxed)){}
}
using Next=uint32_t(__cdecl*)();using Seed=uint32_t(__cdecl*)(uint32_t);
using RandomN=uint32_t(WINAPI*)(void*,void*,void*,void*);
static Next original_next;static Seed original_seed;static RandomN original_random;
static __declspec(noinline) void before_draw(Mutation& m) {
    Preserve saved;m.ordinal=rng_counters.draws.fetch_add(1)+1;m.sampled=(m.ordinal&255)==0;
    m.stamp=qpc();enter_mutation(m);m.origin=random_scope?random_scope->origin:rng_origin();
    if(!have_checkpoint.load(std::memory_order_acquire))ensure_checkpoint(m.origin);
    if(!index_and_calls(m.index,m.calls))m.flags|=RngReadFault;
    Descriptor d;m.flags|=descriptor(d,m.descriptor_address);m.mask=d.mask;m.seed=d.seed;
    if(random_scope)++random_scope->draws;
    if(m.sampled)m.sample_before=qpc()-m.stamp;
}
static __declspec(noinline) void after_draw(Mutation& m,uint32_t result,uintptr_t caller) {
    Preserve saved;uint64_t begin=m.sampled?qpc():0;
    uint32_t index=0,calls=0;if(!index_and_calls(index,calls))m.flags|=RngReadFault;
    leave_mutation(m);
    auto r=record(RngKind::Draw,m.origin,random_scope?random_scope->id:0,m.stamp);r.flags|=m.flags;
    r.data[0]=result;r.data[1]=m.index;r.data[2]=index;r.data[3]=caller_rva(caller);
    r.data[4]=m.descriptor_address;r.data[5]=m.mask;r.data[6]=m.calls;r.data[7]=calls;
    store_u64(r.data+8,m.ordinal);r.data[10]=r.data[3]==kRandomRawReturn?1:r.data[3]==kMathRawReturn?2:0;
    store_u64(r.data+11,m.origin.parent_call);r.data[14]=m.seed;emit(r);
    if(m.sampled)sample_cost(m.sample_before+qpc()-begin);
}
static uint32_t __cdecl hook_next() {
    if(!enabled.load(std::memory_order_relaxed))return original_next();
    HookUse use;if(!enabled.load())return original_next();
    Mutation m;before_draw(m);uint32_t result=original_next();
    after_draw(m,result,uintptr_t(_ReturnAddress()));return result;
}
static __declspec(noinline) void before_seed(Mutation& m,uint32_t seed,uintptr_t caller) {
    Preserve saved;m.stamp=qpc();m.origin=random_scope?random_scope->origin:rng_origin();enter_mutation(m);
    if(!index_and_calls(m.index,m.calls))m.flags|=RngReadFault;
    // The guarded constructor calls MT_SEED before publishing RNG_OBJECT.
    // Accept a null descriptor only inside this exact first-seed invocation.
    m.initializing=!m.flags&&caller_rva(caller)==kRngInitialSeedReturn&&seed==kRngInitialSeed&&
        m.index==625&&m.calls==0&&rng_counters.draws.load()==0&&rng_counters.seeds.load()==0&&mutators.load()==1;
    if(!have_checkpoint.load())ensure_checkpoint(m.origin,false,m.initializing);
}
static __declspec(noinline) void after_seed(Mutation& m,uint32_t seed,uintptr_t caller) {
    Preserve saved;uint32_t index=0,calls=0;if(!index_and_calls(index,calls))m.flags|=RngReadFault;
    leave_mutation(m);rng_counters.seeds.fetch_add(1);
    auto r=record(RngKind::Seed,m.origin,random_scope?random_scope->id:0,m.stamp);r.flags|=m.flags;
    r.data[0]=seed;r.data[1]=m.index;r.data[2]=index;r.data[3]=caller_rva(caller);r.data[4]=calls;
    Descriptor d;Addr address=0;r.flags|=descriptor(d,address,m.initializing);r.data[5]=address;r.data[6]=d.seed;r.data[7]=d.mask;emit(r);
    checkpoint(m.origin,RngCheckpoint::Reseed,m.initializing);
}
static uint32_t __cdecl hook_seed(uint32_t seed) {
    if(!enabled.load(std::memory_order_relaxed))return original_seed(seed);
    HookUse use;if(!enabled.load())return original_seed(seed);
    Mutation m;before_seed(m,seed,uintptr_t(_ReturnAddress()));uint32_t result=original_seed(seed);
    after_seed(m,seed,uintptr_t(_ReturnAddress()));return result;
}
static void string_argument(const RandomScope& s) {
    auto r=record(RngKind::StringArg,s.origin,s.id,s.stamp);r.data[0]=s.input.payload&65535;
    Addr table=0,strings=0,text=0;uint32_t count=0;
    if(copy(s.vm+0x2f2c,table)&&table&&copy(table+0x14,count)&&count<=65535&&r.data[0]<count) {
        if(!r.data[0]){r.data[1]=1;emit(r);return;}
        if(copy(table+0x1c,strings)&&copy(strings+r.data[0]*4,text))
            r.data[1]=uint32_t(ct_safe_string(text,reinterpret_cast<char*>(r.data+2),72));
    }
    if(!r.data[1]){r.flags|=RngReadFault;rng_counters.read_faults.fetch_add(1,std::memory_order_relaxed);}emit(r);
}
static __declspec(noinline) void before_random(RandomScope& s,Addr state,Addr opcode) {
    Preserve saved;s.previous=random_scope;s.id=next_operation.fetch_add(1);s.stamp=qpc();s.overlap=rng_counters.overlaps.load();
    Addr owner=0,scene=0;uint32_t count=0;
    // Exact chain used by ActionRandom: script_state -> VM -> shared Scene -> VM.
    if(copy(state,owner)&&owner&&copy(owner+0x5c,scene)&&scene&&copy(scene+0x104,s.vm)&&s.vm&&
       copy(s.vm+0x4304,count)&&count>0&&count<=1256&&copy(s.vm+0x2f64+(count-1)*4,s.operand)&&copy(s.operand,s.input))s.flags|=RngArgOk;
    else s.flags|=RngReadFault;
    s.origin=rng_origin(s.vm);if(!index_and_calls(s.index,s.calls))s.flags|=RngReadFault;
    Descriptor d;Addr address=0;s.flags|=descriptor(d,address);s.mask=d.mask;
    if(s.vm){uint32_t depth=0;if(copy(s.vm+0x2ea4,depth)&&depth<32)copy(s.vm+0x2e24+depth*4,s.function);}
    // This is the operation ID, not a draw ordinal. Even an undefined
    // operand or a bound of one enters here exactly once.
    if(config.rng_sites)observe_rng_site(s.origin,s.id,s.stamp,s.vm,state,s.function,opcode);
    random_scope=&s;rng_counters.calls.fetch_add(1);
    if(!have_checkpoint.load())ensure_checkpoint(s.origin);
    if((s.flags&RngArgOk)&&s.input.type==String)string_argument(s);
    s.sampled=(s.id&255)==0;if(s.sampled)s.sample_before=qpc()-s.stamp;
}
static __declspec(noinline) void after_random(RandomScope& s) {
    Preserve saved;uint64_t begin=s.sampled?qpc():0;RawValue result{};uint32_t index=0,calls=0;
    if(s.operand&&copy(s.operand,result))s.flags|=RngResultOk;else s.flags|=RngReadFault;
    if(!index_and_calls(index,calls))s.flags|=RngReadFault;
    if(s.overlap!=rng_counters.overlaps.load())s.flags|=RngConcurrent;
    auto r=record(RngKind::RandomN,s.origin,s.id,s.stamp);r.flags|=s.flags;
    r.data[0]=s.vm;r.data[1]=s.input.object;r.data[2]=s.input.type;r.data[3]=s.input.payload;
    r.data[4]=result.object;r.data[5]=result.type;r.data[6]=result.payload;
    uint32_t n=0;if((s.flags&RngArgOk)&&rng_primitive_bound(s.input,n)){r.flags|=RngBoundKnown;r.data[7]=n;r.data[8]=n?n:1;}
    if((s.flags&RngArgOk)&&s.input.type==Undefined)r.flags|=RngUndefined;
    r.data[9]=s.draws;r.data[10]=s.index;r.data[11]=index;r.data[12]=s.calls;r.data[13]=calls;
    r.data[14]=s.mask;r.data[15]=s.function;store_u64(r.data+16,s.origin.parent_call);emit(r);
    random_scope=s.previous;
    if(s.sampled)sample_cost(s.sample_before+qpc()-begin);
}
static uint32_t WINAPI hook_random(void* state,void* opcode,void* result,void* abort) {
    if(!enabled.load(std::memory_order_relaxed))return original_random(state,opcode,result,abort);
    HookUse use;if(!enabled.load())return original_random(state,opcode,result,abort);
    RandomScope scope;before_random(scope,Addr(uintptr_t(state)),Addr(uintptr_t(opcode)));
    uint32_t ret=original_random(state,opcode,result,abort);after_random(scope);return ret;
}
void rng_tick(const RngOrigin& origin,bool begin,bool boundary) {
    if(!rng_queue)return;
    if(begin)ensure_checkpoint(origin,true);
    if(!boundary)return; // Checkpoints, seeds and draws stay independent of marker sampling.
    auto r=record(begin?RngKind::TickBegin:RngKind::TickEnd,origin);
    if(!index_and_calls(r.data[0],r.data[1]))r.flags|=RngReadFault;
    Descriptor d;Addr address=0;r.flags|=descriptor(d,address);r.data[2]=d.seed;r.data[3]=d.mask;
    store_u64(r.data+4,rng_counters.draws.load());store_u64(r.data+6,rng_counters.seeds.load());
    r.data[8]=address;
    if(mutators.load())r.flags|=RngConcurrent;emit(r);
}
bool rng_create_hooks(char* error,size_t capacity) {
    struct H {uint32_t rva;void* target;void** original;};
    H hooks[]={{kMtNext,(void*)hook_next,(void**)&original_next},{kMtSeed,(void*)hook_seed,(void**)&original_seed},
        {kRandomN,(void*)hook_random,(void**)&original_random}};
    for(auto& h:hooks) {
        startup_checkpoint("rng_hook_create_begin",h.rva);
        auto status=MH_CreateHook((void*)(rng_base+h.rva),h.target,h.original);
        if(status==MH_OK)status=MH_QueueEnableHook((void*)(rng_base+h.rva));
        if(status!=MH_OK){snprintf(error,capacity,"RNG hook RVA %x: %s",h.rva,MH_StatusToString(status));return false;}
    }
    return true;
}
static void io_failure(){rng_counters.file_errors.fetch_add(1);enabled=false;stop_requested=true;}
bool rng_prepare(uintptr_t base,const wchar_t* path,LogSink* sink) {
    rng_base=base;rng_queue=new(std::nothrow) Ring<RngRecord,16384>;
    if(!rng_queue)return false;
    rng_sink=sink;
    if(!sink) {
        rng_file=_wfopen(path,L"wb");if(!rng_file)return false;
        static char buffer[1<<20];setvbuf(rng_file,buffer,_IOFBF,sizeof(buffer));
    }
    RngFileHeader h{};memcpy(h.magic,"CCTRNG01",8);h.version=1;h.record_size=sizeof(RngRecord);h.frequency=qpc_frequency;h.pid=GetCurrentProcessId();
    auto digit=[](char c)->unsigned{return c>='0'&&c<='9'?unsigned(c-'0'):unsigned(c-'a'+10);};
    for(unsigned i=0;i<32;++i)h.exe_sha256[i]=uint8_t((digit(kExeHash[2*i])<<4)|digit(kExeHash[2*i+1]));
    if(rng_write(&h,sizeof(h),1)!=1||!rng_flush()){
        io_failure();if(rng_file)fclose(rng_file);rng_file=nullptr;rng_sink=nullptr;return false;
    }
    return true;
}
unsigned rng_drain(unsigned limit) {
    if((!rng_file&&!rng_sink)||rng_counters.file_errors.load())return 0;
    RngRecord batch[128];unsigned total=0;
    while(total<limit){unsigned n=0;while(n<128&&total+n<limit&&rng_queue->pop(batch[n]))++n;
        if(!n)break;if(rng_write(batch,sizeof(RngRecord),n)!=n){io_failure();break;}total+=n;}
    return total;
}
bool rng_flush(){if(rng_file&&fflush(rng_file)){io_failure();return false;}return !rng_sink||rng_sink->good();}
void rng_finish(bool callbacks_complete) {
    if(!rng_file&&!rng_sink)return;
    if(!rng_counters.file_errors.load()) {
        while(rng_drain()){}
        auto r=record(RngKind::End,{});r.seq=rng_counters.records.fetch_add(1)+1;
        if(!callbacks_complete||rng_counters.dropped.load()||rng_counters.read_faults.load()||rng_counters.overlaps.load()||rng_counters.descriptor_mismatches.load())r.flags|=RngIncomplete;
        store_u64(r.data,rng_counters.draws.load());store_u64(r.data+2,rng_counters.calls.load());store_u64(r.data+4,rng_counters.seeds.load());
        store_u64(r.data+6,rng_counters.dropped.load());r.data[8]=rng_counters.read_faults.load();r.data[9]=rng_counters.overlaps.load();
        r.data[10]=rng_counters.descriptor_mismatches.load();r.data[11]=rng_counters.initialization_observations.load();
        store_u64(r.data+12,rng_counters.samples.load());
        store_u64(r.data+14,rng_counters.sample_qpc.load());store_u64(r.data+16,rng_counters.sample_max_qpc.load());
        if(rng_write(&r,sizeof(r),1)!=1)io_failure();rng_flush();
    }
    if(rng_file)fclose(rng_file);rng_file=nullptr;rng_sink=nullptr;
}
}
