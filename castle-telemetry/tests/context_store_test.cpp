#include "../src/context_store.hpp"
#include <cassert>
struct Tables {unsigned value=0;};
struct State {unsigned vm=0; Tables* tables=nullptr;};
int main(){
    ct::ContextStore<State, Tables, 64>::Block slots[64];
    ct::ContextStore<State, Tables, 64> registry(slots);
    State* saved[256]{};
    for(unsigned i=0;i<256;++i){
        assert(!registry.find(i+1));
        auto* p=saved[i]=registry.append();
        assert(p && p->tables && !p->vm && !p->tables->value);
        p->vm=i+1;p->tables->value=900+i;
    }
    for(unsigned i=0;i<256;++i){
        auto* p=registry.find(i+1);
        assert(p==saved[i] && p->tables->value==900+i);
    }
}
