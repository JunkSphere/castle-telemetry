#include "../src/player_ping.hpp"
#include <cassert>
#include <map>

using namespace ct;
struct Fixture {
    std::map<Addr,uint32_t> words;
    Addr replaced=0;
    unsigned reads=0;
    static bool copy(void* ptr,Addr p,void* dest,size_t n){
        auto& data=*static_cast<Fixture*>(ptr);
        const auto it=data.words.find(p);
        if(it==data.words.end() || n>4)return false;
        std::memcpy(dest,&it->second,n);
        if(p==data.replaced && ++data.reads==1)data.words[p]=0;
        return true;
    }
    std::string sample(){
        std::string json;
        append_player_ping(json,player_ping({this,copy},0x400000));
        return json;
    }
};
int main(){
    constexpr Addr mgr=0x10000,net=0x20000,session=0x30000,local=0x40000,
        second=0x50000,fourth=0x60000,peer=0x70000;
    Fixture f;
    assert(f.sample().empty());
    f.words={
        {0x791284,mgr},{mgr+0x18,1},{mgr+0x771,1},{mgr+0xc,net},
        {net,0x5cbc54},{net+0xc,session},{session,0x5cbef8},
        {session+0x11c,3},{session+0x2c,fourth},{session+0x30,local},{session+0x34,second},
        {local,0x5cbd50},{local+0x58,1},{local+0x5a,4},{local+0x4c,0},
        {second,0x5cbd50},{second+0x58,2},{second+0x5a,0},{second+0x4c,peer},
        {fourth,0x5cbd50},{fourth+0x58,4},{fourth+0x5a,0},{fourth+0x4c,peer},
        {peer+0x98,0x10},{peer+0x18,42}
    };
    const char* full=R"(,"ping_ms":[0,42,null,42],"ping_local":[true,false,null,false])";
    const char* last=R"(,"ping_ms":[0,null,null,42],"ping_local":[true,null,null,false])";
    const char* offline=R"(,"ping_ms":[0,null,null,null],"ping_local":[true,false,null,false])";
    assert(f.sample()==full);
    for(Addr invalid:{0x791284u,mgr+0x18,mgr+0x771,mgr+0xc,net,net+0xc,session,session+0x11c}){
        auto broken=f;
        broken.words.erase(invalid);
        assert(broken.sample().empty());
    }
    for(Addr changing:{0x791284u,mgr+0xc,net+0xc,session+0x11c}){
        auto transient=f;
        transient.replaced=changing;
        assert(transient.sample().empty());
    }
    for(Addr invalid:{second,second+0x4c,second+0x58,second+0x5a,session+0x34}){
        auto broken=f;
        broken.words.erase(invalid);
        assert(broken.sample()==last);
    }
    for(Addr changing:{second+0x4c,second+0x58,session+0x34}){
        auto transient=f;
        transient.replaced=changing;
        assert(transient.sample()==last);
    }
    for(auto setting:std::map<Addr,uint32_t>{{mgr+0x18,0},{mgr+0x771,0},{net,1},{session+0x11c,5}}){
        auto invalid=f;
        invalid.words[setting.first]=setting.second;
        assert(invalid.sample().empty());
    }
    for(auto setting:std::map<Addr,uint32_t>{{peer+0x98,1},{peer+0x18,0x7fffffff}}){
        auto invalid=f;
        invalid.words[setting.first]=setting.second;
        assert(invalid.sample()==offline);
        invalid.words.erase(setting.first);
        assert(invalid.sample()==offline);
    }
    f.replaced=peer+0x98;
    assert(f.sample()==offline);
    f.replaced=0;
    f.words[peer+0x98]=0x10;
    f.words[second+0x58]=4;
    assert(f.sample()==R"(,"ping_ms":[0,null,null,null],"ping_local":[true,null,null,null])");
    f.words[second+0x58]=2;
    f.words[peer+0x18]=0;
    assert(f.sample()==R"(,"ping_ms":[0,0,null,0],"ping_local":[true,false,null,false])");
    f.words[second+0x4c]=0xfffffff0;
    f.words[fourth+0x5a]=4;
    f.words[peer+0x18]=123;
    assert(f.sample()==R"(,"ping_ms":[0,null,null,123],"ping_local":[true,false,null,true])");
    f.words[second+0x4c]=0;
    assert(f.sample()==R"(,"ping_ms":[0,null,null,123],"ping_local":[true,false,null,true])");
}
