// Deterministic synthetic VM fixture. No game, scripts or PAKs required.
// Passing a filename writes the portable test session used by Studio.
#include "../src/attribute_writer.hpp"
#include "../src/display_tree.hpp"
#include "../src/world.hpp"
#include <cassert>
#include <fstream>
#include <iostream>
using namespace ct;
struct Fake {
    std::vector<unsigned char> b=std::vector<unsigned char>(0x30000);
    static bool copy(void* p,Addr a,void* d,size_t n) {
        auto& b=static_cast<Fake*>(p)->b;
        if(a<0x10000||uint64_t(a-0x10000)+n>b.size())return false;
        std::memcpy(d,b.data()+a-0x10000,n);return true;
    }
    template<class T>void put(Addr a,T v){assert(a>=0x10000&&uint64_t(a-0x10000)+sizeof(T)<=b.size());std::memcpy(b.data()+a-0x10000,&v,sizeof(v));}
    void table(Addr o,std::vector<std::pair<uint16_t,Cell>> v){
        Addr ent=o+0x200,cell=o+0x600;
        put(o+4,uint32_t(v.size()));put(o+8,ent);
        for(auto& pair:v){
            put(ent,Entry{pair.first,0,cell});put(cell,pair.second);ent+=8;cell+=12;
        }
    }
    void clip(Addr o,Addr parent,uint16_t name){
        put(o+0x18,Clip);put(o+0xb2,name);put(o+0xc4,parent);put(o+0xe8,o+1);if(parent)put(parent+0xc8,o);
        put(o+0x4c,uint16_t(0x101));put(o+0x28,100.f);put(o+0x2c,100.f);
        put(o+0xf4,uint16_t(200));
    }
};
static Cell I(int n){return {0,Int,uint32_t(n)};}
static Cell B(bool value){return {0,Bool,uint32_t(value)};}
static Cell Obj(Addr a){return {a,Object,0};}
static bool stop(void*){return true;}
int main(int argc,char**argv){
    Fake f;Memory m{&f,Fake::copy};AttrScratch buf{}; AttrConfig cfg;AttributeWriter writer;
    constexpr Addr actor=0x11000,body=0x12000,world=0x13000,part=0x14000,item=0x15000,arr=0x16000,stats=0x17000,entries=0x18000;
    {
        Fake f;Memory m{&f,Fake::copy};
        f.clip(actor,0,2);f.clip(body,actor,0);f.clip(part,body,0);f.clip(item,part,0);
        f.put(body+0xf4,uint16_t(41));f.put(body+0xf2,uint16_t(30));f.put(part+0xf4,uint16_t(2));
        f.put(item+0xf4,uint16_t(9));f.put(item+0xf2,uint16_t(4));
        Motion pose{};anonymous_timeline(m,actor,pose);
        assert(pose.prompt_frame==4&&pose.prompt_frames==9);
        f.put(part+0xf2,uint16_t(2));pose={};anonymous_timeline(m,actor,pose);
        assert(!pose.prompt_frame);
        f.put(part+0xb2,uint16_t(58));f.put(part+0x44,18.f);f.put(part+0x48,-50.f);
        BodyParts parts;sample_parts(m,body,parts,[](uint16_t id,char* s,unsigned){std::strcpy(s,"head");return id==58;});
        assert(parts.count==1&&parts.part[0].frame==2&&parts.part[0].x==18&&parts.part[0].y==-50);
    }
    {
        Fake f;Memory m{&f,Fake::copy};
        f.clip(actor,0,2);f.put(actor+0x20,int32_t(-55));f.put(actor+0xec,uint8_t(128));
        auto val=display_state(m,actor);assert(val.valid&&val.visible&&val.depth==-55);
        f.put(actor+0xec,uint8_t(1));assert(!display_state(m,actor).visible);
        f.clip(body,actor,0);f.clip(part,actor,0);
        f.put(actor+0xc8,body);f.put(body+0xbc,part);f.put(part+0xbc,Addr(0));
        f.put(body+0xf4,uint16_t(5));f.put(body+0xf2,uint16_t(3));
        f.put(part+0xf4,uint16_t(2));f.put(part+0xf2,uint16_t(1));
        Motion lock{};anonymous_timeline(m,actor,lock);
        assert(lock.child_frame==3&&lock.inner_frame==1);
        f.put(part+0xf4,uint16_t(5));lock={};anonymous_timeline(m,actor,lock);
        assert(!lock.child_frame&&!lock.inner_frame);
    }
    {
        Fake clips;
        Memory reader{&clips,Fake::copy};
        clips.clip(actor,0,2);clips.clip(body,actor,0);
        clips.put(body+0xf2,uint16_t(9));
        auto sample=[&](){auto pose=motion(reader,actor,0);anonymous_timeline(reader,actor,pose);return pose;};
        auto pos=sample();
        assert(pos.child_frame==9&&pos.child_frames==200);
        assert(motion_json(pos,{}).find("\"child_frame\":9,\"child_frames\":200")!=std::string::npos);
        auto named=motion(reader,actor,body);anonymous_timeline(reader,actor,named);assert(!named.child_frames);
        clips.clip(part,actor,0);clips.put(part+0xbc,body);assert(!sample().child_frame);
        clips.put(part+0xb2,uint16_t(27));assert(sample().child_frame==9);
        clips.put(body+0xf2,uint16_t(201));assert(!sample().child_frame);
        clips.put(body+0xf2,uint16_t(0));assert(sample().child_frame==1);
        clips.put(body+0xbc,part);assert(!sample().child_frame);
        clips.put(body+0xbc,uint32_t(0));clips.put(body+0xc4,world);assert(!sample().child_frame);
    }
    {
        Fake clips;Memory mem{&clips,Fake::copy};
        clips.clip(actor,0,1);clips.clip(body,actor,13);clips.clip(part,body,13);
        clips.clip(item,body,26);clips.put(item+0xbc,part);
        clips.put(body+0xf4,uint16_t(3));clips.put(part+0xf4,uint16_t(22));
        clips.put(part+0xf2,uint16_t(7));clips.put(item+0xf4,uint16_t(5));
        auto pose=motion(mem,actor,body);nested_timeline(mem,body,13,26,pose);
        assert(pose.inner_frame==7&&pose.inner_frames==22&&pose.laser_frame==1&&pose.laser_frames==5);
        assert(motion_json(pose).find("\"inner_frame\":7")!=std::string::npos);
        clips.put(part+0xf2,uint16_t(23));clips.put(body+0xc8,part);
        pose=motion(mem,actor,body);nested_timeline(mem,body,13,26,pose);
        assert(!pose.inner_frame&&!pose.laser_frame);
    }
    f.clip(world,0,1);f.table(world,{{25,B(true)}});
    f.clip(actor,world,2);f.clip(body,actor,13);f.clip(part,body,14);
    assert(weapon_owner(m,part,25)==actor);
    assert(!weapon_owner(m,part,27));
    f.put(actor+0x28,-92.f);f.put(actor+0x2c,104.f);
    auto pose=motion(m,actor,body);
    assert(pose.frame==1&&pose.root.x==-92&&pose.root.y==104);
    assert(motion_json(pose).find("\"left\"")!=std::string::npos);
    f.put(actor+0x4c,uint8_t(0));f.put(actor+0x34,90.f);
    pose=motion(m,actor,body);
    assert(std::abs(pose.root.x-90.f)<0.01f&&motion_json(pose).find("facing")==std::string::npos);
    f.put(actor+0x4c,uint8_t(1));
    assert(pool_name("animal1")==1&&pool_name("fx200")==MaxAnimals+200);
    for(auto bad:{"fx","animal","fx01","fx2b","Animal1","fx9000","fx0","animal999"})assert(!pool_name(bad));
    WorldKeys keys;for(unsigned i=0;i<14;++i)keys.id[i]=i+1;
    f.table(actor,{{1,I(12)},{2,I(34)},{3,I(7)},{4,I(9)},{5,I(8)},{6,B(true)}});
    WorldSample sample;
    assert(sample_world(m,actor,keys,true,sample)&&sample.variant==7);
    assert(sample_world(m,actor,keys,false,sample)&&sample.variant==9&&sample.token==part);
    WorldLife life{1,5,actor,part,55,9};assert(life.same(2,actor,sample,55)&&!life.same(3,actor,sample,55));
    {
        WorldSample item{};
        assert(sample_world(m,actor,keys,false,item,true)&&item.token==body&&item.item_selector==part);
        WorldLife checkout{4,55,actor,body,110,9};
        FxStart origin{};origin.item_checkout=true;origin.object=actor;
        f.put(actor+0xe8,uint32_t(753));origin.cookie=753;
        f.put(actor+0xf2,uint16_t(53));f.put(actor+0xf4,uint16_t(227));origin.frame=53;origin.frames=227;
        assert(origin.item_matches(m,actor));
        origin.cookie=752;assert(!origin.item_matches(m,actor));origin.cookie=753;
        origin.frame=54;assert(!origin.item_matches(m,actor));
        f.put(body+0xc8,uint32_t(0));
        assert(!sample_world(m,actor,keys,false,sample)); // stale item_type on pooled FX
        assert(!sample_world(m,actor,keys,false,item,true)); // blanks never create an item
        assert(sample_world(m,actor,keys,false,item,true,body)&&!item.item_selector);
        assert(checkout.same(5,actor,item,110)&&!checkout.same(5,actor,item,111));
        assert(!checkout.same(6,actor,item,110));
        f.put(body+0xc8,part);
        assert(sample_world(m,actor,keys,false,item,true,body)&&item.item_selector==part);
        assert(checkout.same(5,actor,item,110));
        f.put(body+0xc8,uint32_t(0));
    }
    f.table(actor,{{1,I(12)},{2,I(34)},{3,I(7)},{6,B(false)}});
    assert(!sample_world(m,actor,keys,true,sample));
    {
        Fake fx;Memory mem{&fx,Fake::copy};WorldSample shot{};
        for(unsigned i=0;i<WorldKeyCount;++i)keys.id[i]=i+1;
        fx.clip(actor,0,42);fx.clip(body,actor,13);fx.clip(part,0,52);
        fx.put(actor+0xf2,uint16_t(45));fx.put(body+0x48,-56.f);
        fx.put(body+0x4e,uint8_t(1));fx.put(body+0x30,-12.f);
        auto load=[&](Cell type,Cell kind,Cell shadow,Cell power){
            fx.table(actor,{{1,I(12)},{2,I(34)},{4,type},{15,shadow},{16,kind},{17,I(-15)},{18,I(0)},{21,power}});
        };
        fx.table(part,{{6,B(true)}});
        const Cell name{0,String,120};
        load(name,Obj(0),Obj(part),I(9));
        assert(sample_projectile(mem,actor,keys,shot)&&shot.body==body&&shot.token==body);
        assert(shot.values[2].type==String&&shot.values[5].bits==uint32_t(-15));
        auto flight=motion(mem,actor,shot.body);
        assert(flight.frame==45&&flight.body.ty==-56);
        assert(motion_json(flight,{},true).find("\"body_rotation\":-12")!=std::string::npos);
        assert(motion_json(flight).find("body_rotation")==std::string::npos);
        fx.table(part,{{6,B(false)}});assert(!sample_projectile(mem,actor,keys,shot));
        fx.table(part,{{6,B(true)}});load(name,Obj(0),Obj(0),I(9));
        assert(!sample_projectile(mem,actor,keys,shot)); // stale label after impact
        load(name,Obj(0),Obj(part),Obj(0));assert(!sample_projectile(mem,actor,keys,shot));
        load(I(9),I(25),Obj(part),I(13));assert(sample_projectile(mem,actor,keys,shot));
        assert(shot.values[2].status==ReadStatus::Missing); // stale drop type
        fx.clip(item,body,14);assert(!sample_projectile(mem,actor,keys,shot));
        assert(sample_world(mem,actor,keys,false,shot));
        fx.put(actor+0xc8,Addr(0));assert(!sample_projectile(mem,actor,keys,shot));
    }
    {
        // A pooled parent with two independently moving named clips. One
        // still has ink, the other is parked on an empty final frame.
        Fake fx;Memory mem{&fx,Fake::copy};
        for(unsigned i=0;i<WorldKeyCount;++i)keys.id[i]=i+1;
        fx.clip(actor,0,42);fx.clip(item,actor,151);fx.clip(body,actor,150);
        fx.put(actor+0xf2,uint16_t(13));fx.put(actor+0xf4,uint16_t(227));
        fx.put(body+0xbc,item);fx.put(body+0xc8,part);fx.put(part+0x18,uint32_t(0x200));
        fx.put(body+0xf2,uint16_t(24));fx.put(item+0xf2,uint16_t(27));
        fx.put(body+0xf4,uint16_t(27));fx.put(item+0xf4,uint16_t(27));
        fx.put(body+0x44,12.f);fx.put(item+0x44,-9.f);
        fx.put(body+0xb8,uint16_t(1));fx.put(item+0xb8,uint16_t(1)); // both matrices active
        fx.table(actor,{{1,I(12)},{2,I(34)}});
        FxStart start{actor,actor+1,13,227,75,0};
        auto check=[&](bool ink){
            uint16_t label=0;Motion p{};WorldSample s{};
            assert(sample_effect(mem,actor,keys,start,EffectBits,s,p,label)==OtherFxBit);
            assert(s.token==actor&&!p.child_frame&&!p.body_frame&&label==75);
            std::vector<DrawNode> nodes;
            auto status=walk_level(mem,actor,actor,[](Addr,uint16_t,bool){return false;},
                []{return false;},[&](const DrawNode& n){nodes.push_back(n);return true;});
            assert(!(status&DrawPartial)&&nodes.size()==(ink?4u:3u));
            assert(nodes[1].matrix[4]==12.f&&nodes[1].frame==(ink?24:27));
            assert(nodes.back().matrix[4]==-9.f&&nodes.back().frame==27);
            if(ink)assert(nodes[2].parent==2&&!(nodes[2].flags&DrawClip));
        };
        check(true);
        fx.put(body+0xc8,Addr(0));fx.put(body+0xf2,uint16_t(27));check(false);
    }
    {
        Fake fx;Memory mem{&fx,Fake::copy};
        for(unsigned i=0;i<WorldKeyCount;++i)keys.id[i]=i+1;
        fx.clip(actor,0,42);fx.clip(body,actor,13);fx.clip(part,body,0);
        fx.put(actor+0xf2,uint16_t(157));fx.put(part+0xf4,uint16_t(8));fx.put(part+0xf2,uint16_t(5));
        fx.table(actor,{{1,I(12)},{2,I(34)},{4,I(9)},{8,Obj(world)},{21,I(20)},{26,B(true)},{28,I(6)},{29,I(3)}});
        uint16_t label=0;Motion p{};WorldSample s{};
        auto sample_fx=[&](FxStart start={},unsigned enabled=EffectBits){
            label=0;p=Motion{};s=WorldSample{};return sample_effect(mem,actor,keys,start,enabled,s,p,label);
        };
        assert(sample_fx()==SplashBit&&s.values[7].bits==3&&!label);
        assert(!sample_fx({},JumpBit|AuraBit));
        FxStart start{actor,actor+1,157,200,75,SplashBit};
        assert(sample_fx(start)==SplashBit&&label==75);
        fx.table(actor,{{1,I(12)},{2,I(34)},{15,Obj(body)},{26,B(true)}});
        assert(!sample_fx(start)); // A shadowed splash still belongs to flight.
        fx.table(actor,{{1,I(12)},{2,I(34)},{26,B(false)},{27,I(20)}});
        assert(!sample_fx({},SplashBit|ExplosionBit));
        assert(sample_fx()==OtherFxBit);
        assert(effect_kind("impact2")==ImpactBit);
        FxStart spark{actor,actor+1,157,200,75,ImpactBit};
        assert(sample_fx(spark)==ImpactBit&&!sample_fx(spark,OtherFxBit));
        assert(effect_kind("playerbombexplode")==ExplosionBit&&effect_kind("explosion4")==ExplosionBit);
        assert(!effect_kind("explosion5")&&effect_kind("boomerangtrail")==TrailBit);
        fx.put(actor+0xf4,uint16_t(227));fx.put(actor+0xf2,uint16_t(201));fx.put(body+0xf4,uint16_t(26));
        assert(sample_fx()==ExplosionBit&&!sample_fx({},TrailBit));
        fx.put(actor+0xf4,uint16_t(249));fx.put(actor+0xf2,uint16_t(131));fx.put(body+0xf4,uint16_t(45));
        assert(sample_fx()==ExplosionBit&&p.body_frames==45);
        fx.put(actor+0xf2,uint16_t(54));fx.put(body+0xf4,uint16_t(81));
        fx.put(part+0xb2,uint16_t(13));fx.put(part+0xf4,uint16_t(16));
        for(auto type:{74,77,78,23}){
            fx.table(actor,{{1,I(12)},{2,I(34)},{16,I(type)}});
            fx.put(body+0xf2,uint16_t(type));
            if(type==23){
                assert(sample_fx()==ImpactBit);
                FxStart tagged{actor,actor+1,54,249,81,ImpactKind,23};
                assert(sample_fx(tagged)==ExplosionBit&&p.inner_frame==5);
                tagged.burst=24;assert(sample_fx(tagged)==ImpactBit);
            }else{
                assert(sample_fx()==ExplosionBit&&p.inner_frame==5&&p.inner_frames==16);
                assert(!sample_fx({},TrailBit));
            }
        }
        fx.put(body+0xf2,uint16_t(74));
        assert(!sample_fx()); // previous projectile_type cannot select a new visual
        fx.put(body+0xf2,uint16_t(38));fx.put(part+0xf4,uint16_t(21));
        Motion selected{};selected_timeline(mem,body,keys.id[12],selected);
        assert(selected.inner_frame==5&&selected.inner_frames==21);
        fx.table(actor,{{1,I(12)},{2,I(34)},{26,B(false)},{27,I(20)}});
        fx.put(body+0xf2,uint16_t(1));fx.put(actor+0xf4,uint16_t(227));
        fx.put(actor+0xf2,uint16_t(148));fx.put(body+0xf4,uint16_t(16));fx.put(part+0xf4,uint16_t(9));
        fx.put(part+0xb2,uint16_t(13));
        assert(sample_fx()==TrailBit&&p.inner_frame==5);
        fx.put(body+0xf2,uint16_t(12));assert(!sample_fx());
        fx.put(body+0xf2,uint16_t(1));fx.put(actor+0xf4,uint16_t(200));fx.put(actor+0xf2,uint16_t(157));
        fx.put(part+0xb2,uint16_t(0));fx.put(part+0xf4,uint16_t(8));fx.put(body+0xf4,uint16_t(200));
        start.kind=effect_kind("generaljump");
        assert(sample_fx(start)==JumpBit&&p.inner_frame==5&&p.inner_frames==8);
        start.kind=effect_kind("glowset");
        assert(sample_fx(start)==AuraBit&&s.values[2].bits==20);
        fx.put(actor+0xf2,uint16_t(4));assert(!sample_fx(start,AuraBit));
        fx.put(body+0xb2,uint16_t(0));start.frame=4;start.kind=effect_kind("dust_snow");
        assert(sample_fx(start)==DustBit&&p.child_frame==1&&p.child_frames==200&&!p.body_frame);
        fx.put(body+0xf2,uint16_t(200));fx.put(body+0xc8,Addr(0));
        assert(!sample_fx(start)); // blank final frame
        fx.put(body+0xc8,Addr(part));assert(sample_fx(start)==DustBit);
        fx.put(body+0xf2,uint16_t(1));
        start.cookie++;assert(!sample_fx(start));start.cookie--;
        fx.put(actor+0xc8,Addr(0));assert(!sample_fx(start));
        assert(effect_kind("tornadodone")==SplashBit&&effect_kind("area_arrows")==SplashBit);
        assert(effect_kind("saracenwind")==SplashBit&&!effect_kind("splash")&&!effect_kind("arrow"));
        // Two selector positions, a stopped wrapper and a still-live inner spin.
        fx.put(body+0xf4,uint16_t(2));fx.put(part+0xf4,uint16_t(15));fx.put(part+0xf2,uint16_t(15));
        fx.clip(item,part,0);fx.put(item+0xf4,uint16_t(11));fx.put(item+0xf2,uint16_t(8));
        p=motion(mem,actor,body);anonymous_inner(mem,body,p);
        assert(p.inner_frame==15&&p.spin_frame==8&&p.spin_frames==11);
        assert(motion_json(p).find("\"spin_frame\":8")!=std::string::npos);
        fx.clip(stats,part,0);fx.put(stats+0xbc,item);fx.put(stats+0xf4,uint16_t(22));
        p=motion(mem,actor,body);anonymous_inner(mem,body,p);assert(!p.spin_frame);
    }
    f.put(arr+0x18,Array);f.put(arr+0x20,entries);f.put(arr+0x24,uint16_t(2));
    f.put(entries,RawValue{0,Int,0,42});f.put(entries+16,RawValue{0,Float,0,0x422a0000});
    f.put(stats+0x18,Object);f.table(stats,{{1,I(77)},{2,Obj(actor)},{3,Obj(stats)}});
    f.table(body,{{4,I(42)}});f.put(actor+0x134,uint32_t(1));f.put(actor+0x138,item);f.put(item,Entry{24,0,body});
    std::vector<std::pair<uint16_t,Cell>> full;
    for(uint16_t i=1;i<=120;++i)full.emplace_back(i,I(i));
    f.table(actor,full);
    AttributeScanner large{m,buf,cfg,nullptr,nullptr};large.run(actor);
    assert(large.count==120&&!large.issues);
    cfg.limit=16;AttributeScanner limited{m,buf,cfg,nullptr,nullptr};limited.run(actor);
    assert(limited.issues==AttributeCap&&limited.count==16);
    cfg.limit=4096;AttributeScanner timed{m,buf,cfg,nullptr,stop};timed.run(actor);
    assert(timed.issues==AttributeTime&&timed.count==0);
    f.table(actor,{{1,Obj(stats)},{2,Obj(arr)}});cfg.depth=4;cfg.children=true;
    AttributeScanner nested{m,buf,cfg,nullptr,nullptr};nested.run(actor);
    assert(nested.count==11&&!nested.issues);
    f.put(actor+0x200+4,Addr(0xfffffffe));
    AttributeScanner fault{m,buf,cfg,nullptr,nullptr};fault.run(actor);
    assert(fault.issues&AttributeRead);
    AttributeWriter incomplete;
    incomplete.page(1,1,17,0,buf.items,1);
    assert(incomplete.finish(1,1,17,2,0).find("\"flags\":64")!=std::string::npos);
    assert(incomplete.finish(1,2,17,0,0).find("\"reset\":true")!=std::string::npos);
    std::ofstream out;if(argc==2)out.open(argv[1],std::ios::binary);
    const char* labels[]={"","x","y","health","health_max","active","wander","wander_timer","magic_timer","strength","magic","defense","agility","weapon_strength","weapon_defense","weapon_magic","weapon_agility","weapon_critical","weapon_magic_type","weapon_magic_chance","level","resists","mod_wave","weapon","mod_message","priority","prey","chases","skiptarget"};
    constexpr Addr target=0x19000; f.clip(target,0,77);
    for(unsigned i=1;i<sizeof(labels)/sizeof(*labels);++i)writer.intern(1,i,labels[i],1);
    writer.intern(1,300,"bonus round",1);
    cfg.depth=0;cfg.children=false;
    auto cell=[](int i){return "{\"status\":\"ok\",\"type\":4,\"value\":"+std::to_string(i)+"}";};
    out<<"{\"event\":\"session\",\"schema\":1,\"build\":\"synthetic-fields-demo\",\"qpc_frequency\":30000,\"synthetic\":true}\n";
    for(unsigned t=1;t<=5;++t){
        const int uid=t<=3?17:18,hp=t<=3?88-int(t)*7:125;
        std::vector<std::pair<uint16_t,Cell>> actor_data={{1,I(205)},{2,I(70)},{3,I(hp)},{4,I(125)},{5,B(true)},{6,B(t>=2)},{7,I(10)},{8,I(14-t)},{9,I(8)},{10,I(11)},{11,I(6)},{12,I(19)},{13,I(-3)},{14,I(1)},{15,I(1)},{16,I(0)},{17,I(25)},{18,I(0)},{19,I(0)},{20,I(10)},{21,Obj(arr)}};
        if(t==2)actor_data.emplace_back(22,I(0));
        actor_data.emplace_back(23,I(57));
        if(t==2)actor_data.push_back({24,{0,String,300}});
        actor_data.emplace_back(25,I(t<=2?1:t-1));
        actor_data.emplace_back(26,Obj(target));
        actor_data.emplace_back(27,B(true));
        actor_data.emplace_back(28,B(false));
        f.table(actor,actor_data);
        AttributeScanner scan{m,buf,cfg,nullptr,nullptr};scan.stats[0]=21;scan.run(actor);
        assert(!scan.issues&&scan.count==unsigned(t==2?31:29));
        for(unsigned i=0;i<scan.count;i+=AttrPerPage)writer.page(1,t,uid,i,buf.items+i,std::min(scan.count-i,AttrPerPage));
        auto data=writer.finish(1,t,uid,scan.count,scan.issues);
        assert((data.find("\"reset\"")!=std::string::npos)==(t==1||t==4));
        if(t==2)assert(data.find("mod_wave")!=std::string::npos&&data.find("bonus round")!=std::string::npos);
        if(t==3)assert(data.find("[30]")!=std::string::npos);
        f.put(actor+0xf2,uint16_t(15));f.put(body+0xf2,uint16_t(t+3));f.put(body+0xf4,uint16_t(12));
        auto p=motion(m,actor,body);
        const std::string tag=",\"context\":1,\"tick\":"+std::to_string(t)+",\"qpc\":"+std::to_string(t*1000);
        out<<"{\"event\":\"tick_begin\""<<tag<<"}\n";
        out<<"{\"event\":\"camera_state\""<<tag<<",\"frame_valid\":true,\"properties\":{\"left\":"<<cell(-320)<<",\"right\":"<<cell(320)<<",\"top\":"<<cell(-165)<<",\"bottom\":"<<cell(165)<<"}}\n";
        out<<"{\"event\":\"entity\""<<tag<<",\"role\":\"enemy\",\"slot\":1,\"uid\":"<<uid<<motion_json(p,WeaponTrace{t<=3?1u:4u,t<=3?1u:4u,35,57})<<",\"properties\":{\"x\":"<<cell(205)<<",\"y\":"<<cell(70)<<",\"active\":"<<cell(1)<<",\"health\":"<<cell(hp)<<",\"health_max\":"<<cell(125)<<"},\"attrs\":"<<data<<"}\n";
        auto appearance=[&](int u,int k,int w){out<<"{\"event\":\"appearance\""<<tag<<",\"uid\":"<<u<<",\"properties\":{\"e_type\":"<<cell(k)<<",\"helmet\":"<<cell(k)<<",\"shield\":"<<cell(k)<<",\"emblem\":"<<cell(k)<<",\"weapon\":"<<cell(w)<<",\"beefy\":"<<cell(0)<<"}}\n";};
        if(t==1||t==4)appearance(uid,21,57);
        if(t==1)appearance(2,2,6);
        out<<"{\"event\":\"entity\""<<tag<<",\"role\":\"player\",\"object\":\"0x00019000\",\"allocation_cookie\":102401,\"uid\":2,\"slot\":1,\"frame\":9,\"body_frame\":"<<t<<",\"facing\":\"right\",\"x_scale\":100,\"y_scale\":100,\"properties\":{\"x\":"<<cell(-162)<<",\"y\":"<<cell(40)<<",\"active\":"<<cell(1)<<",\"health\":"<<cell(153)<<",\"health_max\":"<<cell(172)<<",\"strength\":"<<cell(20)<<",\"defense\":"<<cell(13)<<",\"magic\":"<<cell(10)<<",\"agility\":"<<cell(15)<<"}}\n";
        out<<"{\"event\":\"entity\""<<tag<<",\"role\":\"animal\",\"uid\":10,\"slot\":1,\"properties\":{\"x\":"<<cell(-268)<<",\"y\":"<<cell(-62)<<",\"active\":"<<cell(1)<<",\"animal_type\":"<<cell(5)<<"}}\n";
        if(t!=5)out<<"{\"event\":\"entity\""<<tag<<",\"role\":\"drop\",\"uid\":11,\"slot\":12,\"properties\":{\"x\":"<<cell(-54)<<",\"y\":"<<cell(120)<<",\"item_type\":"<<cell(9)<<",\"gem_type\":"<<cell(3)<<"}}\n";
        out<<"{\"event\":\"tick_end\""<<tag<<",\"scene\":\"synthetic\",\"scene_status\":\"loaded\",\"flags\":0}\n";
    }
    out<<"{\"event\":\"stopped\",\"stop_reason\":\"normal_process_exit\"}\n";
    if(argc==2){out.close();assert(out);}
    std::cout<<"PASS  attributes, transforms, slot reuse, live FX, weapon owner, arrays, bounds, deltas\n";
}
