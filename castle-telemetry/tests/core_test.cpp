#include "../src/core.hpp"
#include <vector>
#include <thread>
#include <cassert>
#include <iostream>
using namespace ct;
struct Fake {
    std::vector<unsigned char> b=std::vector<unsigned char>(0x4000);
    static bool copy(void* p,Addr a,void* d,size_t n) {
        auto& b=static_cast<Fake*>(p)->b;
        if(a<0x10000 || uint64_t(a-0x10000)+n>b.size())return false;
        std::memcpy(d,b.data()+a-0x10000,n);return true;
    }
    template<class T>void put(Addr a,T v){std::memcpy(b.data()+a-0x10000,&v,sizeof(v));}
};
int main(){
    Fake f;Memory m{&f,Fake::copy};Addr o=0x10000,entries=0x11000,cell=0x11200,child=0x11400;
    f.put(o+0x18,Clip);f.put(o+4,uint32_t(3));f.put(o+8,entries);
    f.put(entries,Entry{3,0,cell});f.put(entries+8,Entry{10,0,cell+12});f.put(entries+16,Entry{11,0,cell+24});
    f.put(cell,Cell{0,Int,123});f.put(cell+12,Cell{0,Float,0x40200000});f.put(cell+24,Cell{child,Object,0});f.put(child+0x18,Clip);
    assert(member(m,o,3).bits==123);assert(member(m,o,10).bits==0x40200000);assert(member(m,o,11).object==child);
    f.put(o+0xc8,child);f.put(child+0xb2,uint16_t(20));assert(member(m,o,20).object==child);
    assert(member(m,o,21).status==ReadStatus::Missing);
    f.put(child+0xbc,child);assert(member(m,o,21).status==ReadStatus::Fault);f.put(child+0xbc,uint32_t(0));
    f.put(o+0x134,uint32_t(1));f.put(o+0x138,entries+24);f.put(entries+24,Entry{24,0,child});
    assert(member(m,o,24).type==Clip);assert(member(m,0x900000,3).status==ReadStatus::Fault);
    int32_t n=0;assert(integer({0,Int,0xffffffffu,ReadStatus::Ok},n)&&n==-1);
    assert(!integer({0,Float,0x7fc00000,ReadStatus::Ok},n));
    Identity id{o,15,42,true,true,false};assert(!needs_new_identity(id,o,15,true,true));
    id.active=false;assert(needs_new_identity(id,o,15,true,true));assert(needs_new_identity(id,o,16,false,false));
    Ring<uint32_t,4> small;for(unsigned i=0;i<4;++i)assert(small.push(i));assert(!small.push(99));
    for(unsigned i=0;i<4;++i){uint32_t v;assert(small.pop(v)&&v==i);}uint32_t v;assert(!small.pop(v));
    Ring<uint32_t,1024> q;constexpr unsigned P=4,N=100000;
    std::atomic<unsigned> done{0};std::vector<std::thread> producers;
    for(unsigned p=0;p<P;++p)producers.emplace_back([&,p]{for(unsigned i=0;i<N;++i){while(!q.push(p*N+i))std::this_thread::yield();}++done;});
    std::vector<bool> seen(P*N);unsigned count=0;
    while(count<P*N){if(q.pop(v)){assert(v<P*N&&!seen[v]);seen[v]=true;++count;}else std::this_thread::yield();}
    for(auto& t:producers)t.join();
    assert(done==P);assert(!q.pop(v));
    std::cout<<"PASS: property cells, temporary values, children, instance tables, fault bounds, identity decisions, queue full/wrap, 400000 concurrent records\n";
}
