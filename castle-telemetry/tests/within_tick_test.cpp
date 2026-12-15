// Portable writer regression. The capture owns the copied values even
// after the original VM cells have changed again.
#include "../src/attribute_writer.hpp"
#include <cassert>
#include <iostream>
using namespace ct;
int main(){
    TickWrites page{};
    page.begin();
    const WriteCell off{Bool,0,0,0,ReadStatus::Ok},on{Bool,1,0,0,ReadStatus::Ok};
    const WriteCell missing{0,0,0,0,ReadStatus::Missing};
    const WriteCell fault{0,0,0,0,ReadStatus::Fault};
    const WriteCell negative{Int,0xfffffffdu,0,0,ReadStatus::Ok};
    const WriteCell text{String,9,0,0,ReadStatus::Ok};
    const WriteCell clip{Clip,0,100000,20,ReadStatus::Ok};
    assert(!changed(on,on)&&!changed(off,fault)&&changed(missing,off));
    auto reused=clip;reused.cookie++;
    assert(changed(clip,reused));
    AttributeWriter w;
    w.intern(10,1,"wander",1);w.intern(10,2,"mod.t",1);w.intern(10,9,"ready",1);
    auto put=[&](uint64_t uid,uint16_t key,WriteCell a,WriteCell b){
        if(!changed(a,b))return;
        auto order=++page.order;
        page.rows[page.used++]={order,100+order,uid,key,a,b};
    };
    put(747,1,off,on);put(747,1,on,on);put(812,2,missing,negative);put(747,1,on,off);
    put(812,2,negative,text);
    assert(page.order==4);
    auto result=w.writes(10,page.rows,page.used);
    assert(result==R"([[1,101,747,"wander",[2,0],[2,1]],[2,102,812,"mod.t",null,[4,4294967293]],[3,103,747,"wander",[2,1],[2,0]],[4,104,812,"mod.t",[4,4294967293],[8,9,"ready",1]]])");
    page.used=0;put(747,1,off,on);assert(page.rows[0].order==5);
    page.begin();assert(!page.used&&!page.issues&&!page.order);
    std::cout<<"Intra-tick wire test passed.\n";
}
