#include "../src/clip_trace.hpp"
#include "../src/identity_cache.hpp"
#include <cassert>
#include <vector>

using namespace ct;
namespace {
constexpr Addr VM=0x10000,Root=0x14000,Actor=0x15000,Child=0x16000,Second=0x17000,Movie=0x19000;
uint8_t image[0x20000]{};
bool copy(void*,Addr at,void* to,size_t n){
    if(at>=sizeof(image)||n>sizeof(image)-at)return false;
    std::memcpy(to,image+at,n);return true;
}
const Memory memory{nullptr,copy};
template<class T> void put(Addr at,T v){
    assert(at<sizeof(image)&&sizeof(v)<=sizeof(image)-at);
    std::memcpy(image+at,&v,sizeof(v));
}
void clip(Addr o,Addr parent,uint32_t life,int depth){
    put(o+0x18,Clip);put(o+0xc4,parent);put(o+0xe8,life);put(o+0x104,Movie);
    put(o+0x20,depth);put(o+0xb0,uint16_t(99));put(o+0xf2,uint16_t(2));
}
ClipSample sample(Addr o){
    ClipSample s{};
    uint32_t issues=0;
    assert(clip_sample(memory,Movie,o,s,issues)&&!issues);
    return s;
}
Identity previous(uint64_t tick){
    Identity id{};
    id.object=Actor;id.uid=50;id.cookie=100;id.actor_tick=tick-1;
    return id;
}
void select(ClipTrace& t,uint64_t tick){
    const auto id=previous(tick);
    t.begin(tick);
    t.select(memory,Actor,&id);
    assert(t.actor==Actor&&t.owner==Movie&&t.uid==50&&!t.issues);
}
void owner_checks(){
    ClipTrace t;
    auto id=previous(9);
    t.begin(9);
    t.select(memory,Actor,nullptr);
    assert(!t.actor&&t.issues==ClipMissing);
    t.select(memory,Child,&id);
    assert(!t.actor&&t.issues==ClipMissing);
    id.actor_tick=6;
    t.select(memory,Actor,&id);
    assert(!t.actor&&t.issues==ClipMissing);
    id=previous(9);
    put(Actor+0xe8,101u);
    t.select(memory,Actor,&id);
    assert(!t.actor&&t.issues==(ClipMissing|ClipLife));
    put(Actor+0xe8,100u);
    for(Addr bad:{0xffffu,UINT32_MAX}){
        t.begin(9);
        put(Actor+0x104,bad);
        t.select(memory,Actor,&id);
        assert(!t.actor&&!t.owner&&!t.uid&&t.issues==(ClipMissing|ClipOwner));
    }
    t.begin(9);
    put(Actor+0x18,Array);
    t.select(memory,Actor,&id);
    assert(!t.actor&&t.issues==(ClipMissing|ClipType));
    put(Actor+0x18,Clip);
    // A missing link and a failed memory read have different causes.
    t.begin(9);
    id.object=sizeof(image)-0x104;
    put(id.object+0x18,Clip);
    t.select(memory,id.object,&id);
    assert(!t.actor&&t.issues==(ClipMissing|ClipRead));
    id=previous(9);
    t.begin(9);
    put(Actor+0x104,VM);
    t.select(memory,Actor,&id);
    assert(t.owner==VM&&t.actor==Actor&&!t.issues);
    put(Actor+0x104,Movie);
    ClipSample s{};
    assert(!clip_sample(memory,t.owner,t.actor,s,t.issues)&&t.issues==ClipOwner);
}

// Drive the production hooks with a slot in a separately loaded movie.
// Only the gameplay context has the name table, stack and actor identity.
constexpr unsigned path_keys[]={0},player_keys[]={1},enemy_keys[]={2};
struct Config {
    bool clip_trace=true;
    unsigned clip_player=1,clip_enemy=0,max_players=1,max_enemies=1,path_count=1;
} config;
struct Tables {ClipTrace clips;IdentityCache identities;};
struct Context {
    Tables* tables;
    uint64_t tick=21,parent_call=70;
    Addr vm=VM,root=Root;
    bool game=true;
    uint16_t names[3]={8,9,10};
};
struct ObserveScope {~ObserveScope(){}};
template<class T> bool read(Addr a,T& value){return memory.read(a,value);}
bool frame_for(Context* c){return c->vm==VM;}
bool name_at(Context& c,uint16_t key,char* name,unsigned size){
    if(c.vm!=VM||key!=12||size<8)return false;
    std::strcpy(name,"advance");return true;
}
enum class Kind {ClipTrace};
struct Event {ClipPage clips{};uint64_t uid=0;uint32_t flags=0;};
Event event(Kind,Context*){return {};}
Event published;
std::vector<Event> pages;
unsigned reject_first=UINT32_MAX;
bool publish(const Event& e){
    if(e.clips.first==reject_first)return false;
    published=e;pages.push_back(e);return true;
}
#ifndef _WIN32
#define __declspec(x)
#endif
#include "../src/clip_observer.inc"
#ifndef _WIN32
#undef __declspec
#endif

void observer_checks(){
    constexpr Addr World=0x1a000,Args=0x1b000;
    clip(Root,0,90,0);put(Root+0x104,VM);
    clip(World,Root,91,1);
    clip(Actor,World,100,7);
    clip(Child,Actor,201,-17);
    put(Root+0xc8,World);put(World+0xb2,uint16_t(8));
    put(World+0xc8,Actor);put(Actor+0xb2,uint16_t(9));
    put(VM+0x2718,0u);put(VM+0x2618,Child);
    put(VM+0x2ea4,0u);put(VM+0x2e24,0x18000u);put(0x18018,0x200u);
    Tables tables;
    Context c{&tables};
    std::atomic<uint64_t> serial{50};
    auto* id=tables.identities.observe(Actor,100,serial,true,true);
    id->actor_tick=c.tick-1;
    begin_clips(c);
    assert(tables.clips.actor==Actor&&tables.clips.owner==Movie&&tables.clips.uid==50);
    auto outer=start_clip(c,Actor,ClipSource::Advance,0,0);
    auto method=start_clip(c,Child,ClipSource::Receiver,12,70);
    clip_write(c,*id,42,6);
    put(Child+0xf2,uint16_t(4));
    finish_clip(c,method);
    put(Args,Args+4);put(Args+4,RawValue{Actor,Clip,0,0});
    auto helper=start_clip(c,Root,ClipSource::Receiver,12,71,1,Args);
    finish_clip(c,helper);
    put(Actor+0xf2,uint16_t(3));
    finish_clip(c,outer);
    flush_clips(c);
    assert(published.uid==50&&!published.flags&&published.clips.used==4);
    const auto* rows=published.clips.rows;
    assert(rows[0].source==ClipSource::Advance&&rows[0].after==3&&!rows[0].name[0]);
    assert(rows[1].source==ClipSource::Receiver&&rows[1].after==4&&rows[1].call==70);
    assert(rows[1].vm_scope.object==Child&&rows[1].function==0x18000);
    assert(rows[2].source==ClipSource::Write&&rows[2].write==6&&rows[2].parent==rows[1].begin);
    assert(rows[2].vm_scope.object==Child&&rows[2].function==0x18000);
    assert(rows[3].source==ClipSource::Argument&&rows[3].before.object==Actor);
    assert(rows[3].call==71&&!std::strcmp(rows[3].name,"advance"));

    // Keep an actor span open through multiple reallocations. A late
    // write must still point at its enclosing call in the last page.
    constexpr unsigned children=4097,total=children+2;
    id->actor_tick=c.tick++;
    begin_clips(c);
    pages.clear();
    outer=start_clip(c,Actor,ClipSource::Advance,0,0);
    for(unsigned i=1;i<=children;++i){
        method=start_clip(c,Child,ClipSource::Receiver,12,i);
        if(i==children)clip_write(c,*id,42,7);
        finish_clip(c,method);
    }
    finish_clip(c,outer);
    flush_clips(c);
    unsigned seen=0;
    for(const auto& e:pages){
        const auto& p=e.clips;
        assert(!e.flags&&e.uid==50&&!p.omitted&&p.total==total&&p.first==seen);
        assert(p.used==((total-seen)<ClipsPerPage?total-seen:ClipsPerPage));
        for(unsigned i=0;i<p.used;++i,++seen){
            const auto& r=p.rows[i];
            assert(r.paired);
            if(!seen){
                assert(r.begin==1&&r.end==2*children+3&&!r.parent&&r.before.object==Actor);
            }else if(seen<=children){
                assert(r.source==ClipSource::Receiver&&r.call==seen&&r.before.object==Child);
                assert(r.parent==1&&r.begin==2*seen&&r.end==r.begin+1+(seen==children));
                assert(!std::strcmp(r.name,"advance"));
            }else{
                assert(r.source==ClipSource::Write&&r.write==7&&r.parent==2*children);
                assert(r.begin==r.end&&r.begin==r.parent+1&&r.before.object==Actor);
            }
        }
    }
    assert(seen==total&&pages.size()==(total+ClipsPerPage-1)/ClipsPerPage);
    const auto* buffer=tables.clips.rows.get();

    // A failed queue submission affects later page flags but does not
    // consume trace storage or change the retained count.
    for(unsigned missing:{ClipsPerPage,2*ClipsPerPage}){
        id->actor_tick=c.tick++;
        begin_clips(c);
        pages.clear();
        reject_first=missing;
        for(unsigned i=0;i<2*ClipsPerPage+1;++i)clip_write(c,*id,42,i+1);
        flush_clips(c);
        assert(tables.clips.issues==ClipQueue&&pages.size()==2);
        assert(!pages[0].flags&&!pages[0].clips.first);
        assert(pages[1].clips.first==3*ClipsPerPage-missing);
        assert(pages[1].flags==(missing==ClipsPerPage?uint32_t(ClipQueue):0u));
        for(const auto& e:pages)assert(!e.clips.omitted&&e.clips.total==2*ClipsPerPage+1);
    }
    reject_first=UINT32_MAX;

    id->actor_tick=c.tick++;
    begin_clips(c);
    assert(!tables.clips.used&&!tables.clips.order&&tables.clips.rows.get()==buffer);
    auto detached=start_clip(c,Child,ClipSource::Advance,0,0);
    put(Child+0xc4,World);
    finish_clip(c,detached);
    assert(!start_clip(c,Child,ClipSource::Receiver,12,72).index);
    put(Child+0xc4,Actor);put(Child+0x104,VM);
    assert(!start_clip(c,Child,ClipSource::Receiver,12,73).index);
    clip_write(c,*id,42,7);
    flush_clips(c);
    assert(published.flags==ClipDetached&&published.clips.used==2);
    assert(!rows[0].paired&&rows[1].paired&&!rows[1].vm_scope.object);
    // A changed owner invalidates the selected actor even when its UID,
    // address and allocation cookie are unchanged.
    id->actor_tick=c.tick++;
    begin_clips(c);
    auto old=start_clip(c,Actor,ClipSource::Advance,0,0);
    put(Actor+0x104,VM);
    finish_clip(c,old);
    put(Actor+0x104,Movie);
    clip_write(c,*id,42,8);
    flush_clips(c);
    assert(published.flags==(ClipDetached|ClipOwner)&&published.clips.used==1&&!rows[0].paired);

    // A null link is distinct from a failed read. The previous actor
    // snapshot still verifies direct writes, but cannot verify a child.
    id->actor_tick=c.tick++;
    put(Actor+0x104,0u);put(Child+0x104,0u);
    begin_clips(c);
    assert(!start_clip(c,Child,ClipSource::Advance,0,0).index);
    clip_write(c,*id,42,9);
    put(Actor+0x104,Movie);
    clip_write(c,*id,42,10);
    flush_clips(c);
    assert(published.uid==50&&published.flags==ClipOwner&&published.clips.used==1);
    assert(rows[0].write==9&&rows[0].paired&&!rows[0].vm_scope.object);
}
}
int main(){
    // The actor is in a loaded movie. Dispatch and write samples still
    // read the scope and function stacks from the active gameplay VM.
    clip(Actor,Root,100,7);clip(Child,Actor,200,-17);clip(Second,Actor,300,3);
    owner_checks();
    ClipTrace t;
    select(t,10);
    assert(t.live(50,sample(Actor)));
    assert(clip_belongs(memory,t.owner,Root,Actor,Child,t.issues));
    assert(!clip_belongs(memory,t.owner,Root,Actor,Root,t.issues));
    auto actor=sample(Actor);
    auto outer=t.open(ClipSource::Advance,actor,2,0,0);
    auto first=t.open(ClipSource::Receiver,sample(Child),2,7,101);
    std::strcpy(t.rows[1].name,"onEnterFrame");
    auto jump=t.open(ClipSource::Receiver,actor,2,8,102);
    put(Actor+0xf2,uint16_t(9));actor=sample(Actor);
    t.close(jump,&actor,9);
    // A replacement occupies the original depth and address on return.
    clip(Child,Actor,201,-17);
    auto replacement=sample(Child);
    t.close(first,&replacement,9);
    assert(t.issues==ClipDetached&&!t.rows[1].paired);
    auto second=sample(Second);
    auto other=t.open(ClipSource::Advance,second,9,0,0);
    auto counter=t.open(ClipSource::Write,actor,9,17,0,42);
    put(VM+0x2718,3u);put(VM+0x2618+3*4,Second);
    put(VM+0x2ea4,4u);put(VM+0x2e24+4*4,0x18000u);put(0x18018,0x200u);
    clip_vm_sample(memory,VM,Root,Actor,t.owner,t.rows[4]);
    assert(t.rows[4].vm_scope.object==Second&&t.rows[4].function==0x18000);
    put(VM+0x2718,64u);put(VM+0x2ea4,32u);
    clip_vm_sample(memory,VM,Root,Actor,t.owner,t.rows[3]);
    assert(!t.rows[3].vm_scope.object&&!t.rows[3].function);
    t.close(counter,&actor,9);
    t.close(other,&second,9);
    t.close(outer,&actor,9);
    assert(t.top==0&&t.used==5&&t.rows[0].end==9);
    assert(t.rows[2].parent==t.rows[1].begin&&t.rows[2].after==9);
    assert(t.rows[4].parent==t.rows[3].begin&&t.rows[4].begin==t.rows[4].end);
    assert(t.rows[1].end<t.rows[4].begin);
    ClipPage page{};
    t.page(page,0);
    std::string json;
    append_clip_trace(json,50,page);
    for(auto token:{"\"after\":null","\"actor_after\":9","\"depth\":-17","\"write_order\":42",
                    "\"coverage\":\"partial\"","\"method\":\"onEnterFrame\"","\"call\":101"})
        assert(json.find(token)!=std::string::npos);
    select(t,11);
    assert(!t.live(51,actor)&&t.issues==ClipLife);
    select(t,12);
    auto reused=actor;reused.cookie++;
    assert(!t.live(50,reused)&&t.issues==ClipLife);
    t.begin(13);
    assert(t.issues==ClipMissing&&!t.actor&&!t.owner&&!t.uid);
    select(t,14);
    put(Child+0xc4,Child);
    assert(!clip_belongs(memory,t.owner,Root,Actor,Child,t.issues)&&(t.issues&ClipDepth));
    put(Child+0xc4,Actor);
    put(Child+0x104,VM);
    assert(!clip_belongs(memory,t.owner,Root,Actor,Child,t.issues));
    assert(!clip_sample(memory,t.owner,Child,replacement,t.issues)&&(t.issues&ClipOwner));
    assert(!clip_belongs(memory,t.owner,Root,Actor,UINT32_MAX,t.issues)&&(t.issues&ClipRead));
    select(t,15);
    // If growth fails, preserve the retained prefix and close any active
    // spans. Retry allocation only after a new tick has started.
    const auto allocate=t.allocate;
    t.allocate=[](uint32_t) noexcept -> ClipEvent* {return nullptr;};
    ClipTrace empty;
    select(empty,15);
    empty.allocate=t.allocate;
    assert(!empty.open(ClipSource::Advance,actor,9,0,0).index);
    empty.page(page,0);
    assert(empty.issues==ClipOverflow&&page.used==0&&page.total==0&&page.omitted==1);
    auto parent=t.open(ClipSource::Advance,actor,9,0,0);
    const auto capacity=t.capacity;
    while(t.used<capacity){
        auto s=t.open(ClipSource::Argument,actor,9,7,0);
        t.close(s,&actor,9);
    }
    assert(!t.open(ClipSource::Argument,actor,9,7,0).index);
    t.allocate=allocate;
    assert(!t.open(ClipSource::Write,actor,9,7,0,8).index);
    t.close(parent,&actor,9);
    assert(t.issues==ClipOverflow&&t.used==capacity&&t.omitted==2&&!t.top);
    t.page(page,0);
    assert(page.omitted==2&&page.total==capacity&&page.rows[0].end==2*capacity);
    select(t,16);
    for(unsigned i=0;i<=capacity;++i){
        auto s=t.open(ClipSource::Argument,actor,9,7,0);
        t.close(s,&actor,9);
    }
    assert(!t.issues&&!t.omitted&&t.used==capacity+1&&t.capacity>capacity);
    select(t,17);
    auto fresh=t.open(ClipSource::Advance,actor,9,0,0);
    t.close(outer,&actor,9);
    assert(t.top==1&&!t.issues);
    t.close(fresh,&actor,9);
    assert(t.top==0&&t.order==2);
    observer_checks();
}
