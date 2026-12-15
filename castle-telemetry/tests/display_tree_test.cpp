#include "../src/display_tree.hpp"
#include <array>
#include <cassert>
#include <iostream>
#include <vector>
using namespace ct;
static std::array<unsigned char,0x20000> area{};
template<class T>void put(Addr at,T value){std::memcpy(area.data()+at,&value,sizeof(value));}
bool copy(void*,Addr at,void* dest,size_t n){if(at+n>area.size())return false;std::memcpy(dest,area.data()+at,n);return true;}
static void add(Addr object,Addr parent,Addr first,Addr next,uint16_t symbol,int depth,bool visible,int frame=1,int total=1,float x=0,float y=0){
    put(object+0x18,uint32_t(total?Clip:0x200));
    put(object+0x20,depth);put(object+0x34,100.f);put(object+0x38,100.f);
    put(object+0x44,x);put(object+0x48,y);put(object+0xb8,uint32_t(1));
    put(object+0xb0,symbol);put(object+0xbc,next);put(object+0xc4,parent);put(object+0xc8,first);
    put(object+0xec,uint8_t(visible?128:0));put(object+0xf2,uint16_t(frame));put(object+0xf4,uint16_t(total));
}
int main(){
    constexpr Addr scene=0x10000, bg=0x11000,game=0x12000,smith=0x13000,body=0x14000,art=0x15000,compass=0x16000,needle=0x17000,other=0x18000;
    add(scene,0,bg,0,0,0,true);
    add(bg,scene,0,game,8,-16381,true,1,1,-50,10);
    add(game,scene,smith,0,109,-16377,true,3,3,100,25);
    add(smith,game,body,compass,70,1843102,true,1,1,249.5f,-99.55f);
    add(body,smith,art,0,69,-16383,true,7,28);
    add(art,body,0,0,40,-16383,true,0,0,5,0);
    add(compass,game,needle,other,101,-16200,false);
    add(needle,compass,0,0,40,-16383,true,0,0);
    add(other,game,0,0,69,-16100,true,21,28);
    Memory m{nullptr,copy};
    {
        DrawNode nodes[3]{};
        sample_colour(m,0,nodes[0]);
        assert(colour_hex(nodes,1).empty());
        const int16_t channels[]={255,100,25,-16,64,0,255,-255};
        std::memcpy(area.data()+0x1b020,channels,sizeof channels);
        sample_colour(m,0x1b000,nodes[1]);
        sample_colour(m,UINT32_MAX,nodes[2]);
        assert(colour_hex(nodes,3)=="01ff0064001900f0ff40000000ff0001ff82");
        assert(draw_hex(nodes,3).size()==264);
    }
    std::vector<DrawNode> v;
    auto sample=[&](Addr level=0x10000) {
        v.clear();
        return walk_level(m,game,level,[](Addr,uint16_t,bool){return false;},[]{return false;},[&](DrawNode n){v.push_back(n);return true;});
    };
    assert(sample()==0 && v.size()==9);
    assert(v[1].symbol==8 && v[1].parent==1 && v[1].matrix[4]==-50);
    assert(v[2].flags&DrawGame);
    assert(v[3].frame==1 && v[4].parent==4 && v[4].total==28 && v[4].frame==7);
    assert(v[5].symbol==40 && v[5].frame==0 && v[5].parent==5);
    assert(!(v[6].flags&DrawVisible) && v[7].parent==7);
    assert(v[8].symbol==69 && v[8].frame==21 && v[8].parent==3);
    // Reused shape from a previous placement. Only bit zero controls whether
    // the native accessor accepts its embedded matrix, even for invalid bytes.
    assert(v[5].matrix[4]==5.f);
    put(art+0xb8,uint32_t(0x80));put(art+0x38,-100.f);put(art+0x3c,INFINITY);put(art+0x48,-286.3f);
    assert(!sample()&&v[5].matrix[0]==100.f&&v[5].matrix[1]==100.f);
    for(int i=2;i<6;++i)assert(v[5].matrix[i]==0.f);
    put(art+0xb8,uint32_t(0x81));assert(sample()&DrawPartial);
    put(art+0x3c,0.f);assert(!sample()&&v[5].matrix[1]==-100.f&&v[5].matrix[5]==-286.3f);
    put(art+0x38,100.f);put(art+0x48,0.f);assert(!sample());
    std::cout<<draw_hex(v.data(),v.size())<<"\n";
    put(body+0xf2,uint16_t(8));assert(!sample()&&v[4].frame==8&&v[8].frame==21);
    std::cout<<draw_hex(v.data(),v.size())<<"\n";
    put(compass+0xec,uint8_t(128));assert(!sample()&&(v[6].flags&DrawVisible));
    std::cout<<draw_hex(v.data(),v.size())<<"\n";
    put(smith+0xbc,other);assert(!sample()&&v.size()==7&&v[6].symbol==69);
    std::cout<<draw_hex(v.data(),v.size())<<"\n";
    constexpr Addr wrapper=0x19000;
    add(wrapper,scene,game,0,110,-16364,true);
    put(bg+0xbc,wrapper);put(game+0xc4,wrapper);
    assert(level_source(m,game,wrapper,scene)==scene);
    assert(verified_map(m,scene,wrapper));
    assert(!verified_map(m,scene,scene));
    assert(!verified_map(m,0,wrapper));
    assert(!verified_map(m,0x1a000,wrapper));
    // No nested gameplay world is necessary for a map. Keep the sibling
    // background and actual child frames, and exactly one map anchor.
    v.clear();
    auto status=walk_level(m,wrapper,scene,[](Addr,uint16_t,bool){return false;},
        []{return false;},[&](DrawNode n){v.push_back(n);return true;});
    assert(status==0 && v.size()==8 && v[1].symbol==8);
    assert(v[2].symbol==110 && (v[2].flags&DrawGame) && !(v[3].flags&DrawGame));
    assert(v[3].parent==3 && v[3].frame==3 && v[3].total==3);
    assert(level_source(m,game,wrapper,0x1a000)==wrapper);
    assert(level_source(m,game,0,0x1a000)==game);
    assert(sample(level_source(m,game,wrapper,scene))==0 && v.size()==8);
    assert(v[1].symbol==8 && v[2].symbol==110 && v[3].symbol==109 && (v[3].flags&DrawGame));
    put(bg+0xbc,game);put(game+0xc4,scene);
    assert(sample(0)==DrawWorldOnly&&v[0].flags&DrawGame);
    put(body+0xbc,body);assert(sample()&DrawPartial);
    put(body+0xbc,0u);put(body+0xc4,game);assert(sample()&DrawPartial);
    put(body+0xc4,smith);put(body+0xc8,0x12340000u);assert(sample()&DrawPartial);
    put(body+0xc8,art);put(body+0x44,INFINITY);assert(sample()&DrawPartial);
    put(body+0x44,0.f);put(game+0xc8,game);assert(sample()&DrawPartial);
}

