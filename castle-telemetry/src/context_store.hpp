#pragma once
#include <new>
namespace ct {
// Callers serialize find/append. Once published, Context and table addresses
// must stay stable for thread-local caches and for nested dispatches.
template<class State, class Tables, unsigned Inline>
class ContextStore {
public:
    // Leave unused tables in zero-fill storage, including tables containing
    // nonzero default member initializers. Construct only after validation.
    struct Block {alignas(Tables) unsigned char data[sizeof(Tables)];};
private:
    State initial[Inline]{};
    Block (&local)[Inline];
    unsigned used=0;
    struct Extra {State item{};Tables storage{};Extra *next=nullptr;};
    Extra* head=nullptr;
public:
    explicit ContextStore(Block (&slots)[Inline]) noexcept:local(slots){}
    ContextStore(const ContextStore&)=delete;
    ContextStore& operator=(const ContextStore&)=delete;
    ~ContextStore(){
        for(unsigned i=0;i<used;++i)initial[i].tables->~Tables();
        while(head){auto* p=head;head=p->next;delete p;}
    }
    State* find(unsigned vm) noexcept {
        for(unsigned i=0;i<used;++i)if(initial[i].vm==vm)return &initial[i];
        for(auto* p=head;p;p=p->next)if(p->item.vm==vm)return &p->item;
        return nullptr;
    }
    State* append() noexcept {
        if(used<Inline){
            auto& s=initial[used];s.tables=::new(static_cast<void*>(local[used].data)) Tables{};
            ++used;
            return &s;
        }
        auto* p=new(std::nothrow) Extra;
        if(!p)return nullptr;
        p->item.tables=&p->storage;
        p->next=head;head=p;return &p->item;
    }
};
}
