#include "../src/attributes.hpp"
#include <cassert>

// Synthetic actor with three arrays and one unrelated property. Direct reads
// and nested reads use the same in-memory layout as the recorder.
using namespace ct;
namespace {
constexpr Addr actor=0x10000, entries=actor+0x200, cells=actor+0x300;
constexpr Addr array_base=actor+0x400, stride=0x100;
struct Data {
    unsigned char bytes[0x800]{};
    bool read_unrelated=false;
    template<typename T> void store(Addr at,const T& value){
        assert(at>=actor && at-actor<=sizeof(bytes)-sizeof(T));
        std::memcpy(bytes+at-actor,&value,sizeof(T));
    }
    static bool read(void* context,Addr at,void* out,size_t n){
        Data& data=*static_cast<Data*>(context);
        if(at<actor||n>sizeof(data.bytes)||at-actor>sizeof(data.bytes)-n)return false;
        if((at>=cells+sizeof(Cell)&&at<array_base)||at>=array_base+stride)data.read_unrelated=true;
        std::memcpy(out,data.bytes+at-actor,n);
        return true;
    }
    Data(){
        store(actor+4,uint32_t(4));
        store(actor+8,entries);
        for(unsigned i=0;i<4;++i){
            const Addr cell=cells+Addr(i*sizeof(Cell)),arr=array_base+stride*i;
            store(entries+i*sizeof(Entry),Entry{uint16_t(i+1),0,cell});
            if(i==3){store(cell,Cell{0,Int,11});continue;}
            store(cell,Cell{arr,Object,0});
            store(arr+0x18,Array);
            store(arr+0x20,arr+0x40);
            store(arr+0x24,uint16_t(2));
            store(arr+0x40,RawValue{0,Int,0,17+i});
            store(arr+0x50,RawValue{0,Int,0,42+i});
        }
    }
};
}

int main(){
    Data data;
    Memory memory{&data,Data::read};
    AttrConfig cfg;
    AttrScratch buf{};
    const auto sample=[&](unsigned expected,unsigned flags=0){
        data.read_unrelated=false;
        AttributeScanner scanner{memory,buf,cfg,nullptr,nullptr};
        scanner.stats[0]=1;scanner.stats[1]=2;scanner.stats[2]=3;
        scanner.run(actor);
        assert(scanner.count==expected&&scanner.issues==flags);
    };
    // The Log preset retains all three nested arrays by default.
    sample(13);
    assert(data.read_unrelated);
    cfg.stat_arrays=false;
    sample(4);
    cfg.resistances=true;
    sample(7);
    assert(buf.items[4].parent==1&&buf.items[4].source==Length);
    cfg.enabled=false;
    assert(cfg.collect());
    sample(4);
    assert(!data.read_unrelated);
    assert(buf.items[0].name==1&&buf.items[0].type==Array);
    assert(buf.items[1].source==Length&&buf.items[1].bits==2);
    assert(buf.items[2].source==Element&&buf.items[2].parent==1&&buf.items[2].bits==17);
    assert(buf.items[3].source==Element&&buf.items[3].parent==1&&buf.items[3].bits==42);
    cfg.stat_arrays=true;
    cfg.children=true;
    cfg.depth=4;
    sample(4);
    assert(!data.read_unrelated);
    cfg.resistances=false;
    assert(!cfg.collect());
    sample(0);
    cfg.resistances=true;
    cfg.limit=3;
    sample(3,AttributeCap);
    cfg.limit=AttrLimit;
    data.store(array_base+0x20,UINT32_MAX);
    sample(1,AttributeRead);
    data.store(actor+4,uint32_t(0));
    sample(0);
}
