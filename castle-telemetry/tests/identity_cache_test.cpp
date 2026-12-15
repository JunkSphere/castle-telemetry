#include "../src/identity_cache.hpp"
#include <cassert>
#include <iostream>
using namespace ct;
static IdentityCache cache;
int main(){
    std::atomic<uint64_t> serial{1};
    assert(!cache.observe(0,1,serial));
    // Force a full table before sampling either side of the roster.
    for(unsigned i=0;i<2048;++i)assert(cache.observe(0x10000+0x50*i,i,serial)->uid);
    constexpr unsigned aliases=16+512+1;
    uint64_t saved[aliases]{};
    for(unsigned i=0;i<aliases;++i){
        Addr p=0x400000+i*0x1000;
        auto* life=cache.observe(p,19,serial,true,true);
        saved[i]=life->uid;
        life->family=uint16_t(3+i);life->walk_tick=5;life->weapons.draw_frame=8;
    }
    for(unsigned batch=0;batch<100;++batch){
        for(unsigned j=0;j<3000;++j){
            auto k=batch*3000+j;
            auto* x=cache.observe(0x1000000+k*0x80,k,serial);
            assert(x->uid&&x->family==0&&x->walk_tick==0&&x->object==0x1000000+k*0x80);
        }
        for(unsigned i=0;i<aliases;++i){
            Addr p=0x400000+i*0x1000;
            assert(cache.observe(p,19,serial)->uid==saved[i]);
            auto* life=cache.observe(p,19,serial,true,true);
            assert(life->uid==saved[i]&&life->family==3+i&&life->weapons.draw_frame==8);
        }
        // Change the scene roster repeatedly while keeping the first actor alive.
        for(unsigned i=1;i<aliases;++i){
            Addr p=0x400000+i*0x1000;
            auto* extra=cache.observe(0x5000000+(batch*aliases+i)*0x90,i,serial);
            assert(extra->uid&&extra->family==0);
            assert(cache.observe(p,19,serial,true,true)->uid==saved[i]);
            if(i%100==0)assert(cache.observe(0x400000,19,serial)->uid==saved[0]);
        }
    }
    // The first temporary objects are still addressable after a long run.
    assert(cache.observe(0x10000,0,serial)->uid==1);
    assert(cache.observe(0x10000+0x50*2047,2047,serial)->uid==2048);
    auto* x=cache.observe(0x400000,20,serial,true,true);
    assert(x->uid!=saved[0]&&!x->family&&!x->walk_tick&&!x->weapons.draw_frame);
    auto last=x->uid;
    assert(cache.observe(0x400000,20,serial,true,false)->uid==last);
    x=cache.observe(0x400000,20,serial,true,true);
    assert(x->uid!=last);
    for(unsigned mode=0;mode<5;++mode){
        auto* dormant=cache.observe(0x123,42,serial,true,false);
        dormant->actor_tick=mode==1?9:10;
        dormant->weapons.stat_tick=mode==2?10:11;
        dormant->weapons.stat=22; dormant->weapons.draw_frame=17;
        auto old=dormant->uid;
        auto* live=cache.observe(0x123,mode==3?43:42,serial,true,true,mode==4?0:11);
        assert(live->uid!=old && !live->weapons.draw_frame);
        assert(live->weapons.stat_tick==(mode==0?11:0));
        assert(live->weapons.stat==(mode==0?22:0));
    }
    last=x->uid;cache.clear();
    assert(cache.observe(0x400000,20,serial)->uid!=last);
    std::cout<<"PASS: growable table, 529 aliases, 300000 temporary addresses, roster churn, cookie change, reactivation and reset\n";
}
