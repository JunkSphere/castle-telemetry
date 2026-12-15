#pragma once
#include "core.hpp"
#include <new>

namespace ct {
// One writer (the context's simulation thread). Only a new address takes
// storage. A recycled address updates its life in place. Pages keep existing
// pointers stable across growth and avoid an allocator call per observation.
class IdentityCache {
    struct Entry { Identity life; Entry* next; };
    static constexpr size_t PageSize=128;
    struct Page { Page* previous; Entry entries[PageSize]; };
    Page* pages=nullptr;
    Entry** buckets=nullptr;
    size_t capacity=0, used=0;

    static size_t bucket(Addr object,size_t size) {
        // Mix high bits too; movie clips can have regular alignment.
        uint32_t x=object;
        x=(x^(x>>16))*0x7feb352du;
        x=(x^(x>>15))*0x846ca68bu;
        return (x^(x>>16))&(size-1);
    }
    bool grow() {
        const size_t count=capacity?capacity*2:256;
        if(count<=capacity || count>SIZE_MAX/sizeof(Entry*))return false;
        auto** table=new(std::nothrow) Entry*[count]();
        if(!table)return false;
        for(size_t i=0;i<capacity;++i){
            auto* e=buckets[i];
            while(e){
                auto* next=e->next;
                auto& head=table[bucket(e->life.object,count)];
                e->next=head;head=e;e=next;
            }
        }
        delete[] buckets;buckets=table;capacity=count;
        return true;
    }
public:
    constexpr IdentityCache() noexcept=default;
    IdentityCache(const IdentityCache&)=delete;
    IdentityCache& operator=(const IdentityCache&)=delete;
    ~IdentityCache(){clear();}
    void clear() {
        delete[] buckets;buckets=nullptr;capacity=used=0;
        while(pages){auto* previous=pages->previous;delete pages;pages=previous;}
    }
    Identity* find(Addr object) const {
        if(!object||!capacity)return nullptr;
        for(auto* e=buckets[bucket(object,capacity)];e;e=e->next)
            if(e->life.object==object)return &e->life;
        return nullptr;
    }
    Identity* observe(Addr object,uint32_t cookie,std::atomic<uint64_t>& serial,
                      bool known=false,bool active=false,uint64_t entity_tick=0) {
        if(!object)return nullptr;
        Entry* e=capacity?buckets[bucket(object,capacity)]:nullptr;
        while(e&&e->life.object!=object)e=e->next;
        if(!e){
            // If a larger hash table cannot be allocated, existing buckets
            // can still accept more entries. Never evict a live actor.
            if(used>=capacity && used%PageSize==0 && !grow() && !capacity)return nullptr;
            if(used%PageSize==0){
                auto* page=new(std::nothrow) Page;
                if(!page)return nullptr;
                page->previous=pages;pages=page;
            }
            e=&pages->entries[used++%PageSize];
            auto& head=buckets[bucket(object,capacity)];
            e->next=head;head=e;
        }
        auto& life=e->life;
        if(needs_new_identity(life,object,cookie,known,active)){
            // The game can initialise weapon stats before our first active
            // snapshot. Retain only a *new call on this tick* on the same
            // allocation, sampled inactive on the immediately preceding tick.
            // Never carry a previous life's draw selector or older stats.
            WeaponTrace init{};
            if(entity_tick && life.uid && life.object==object && life.cookie==cookie &&
               known && active && life.active_known && !life.active &&
               life.actor_tick==entity_tick-1 && life.weapons.stat_tick==entity_tick){
                init.stat_tick=entity_tick;
                init.stat=life.weapons.stat;
            }
            life={};life.object=object;life.cookie=cookie;life.weapons=init;
            life.uid=serial.fetch_add(1,std::memory_order_relaxed);
        }
        if(known){life.active_known=true;life.active=active;}
        return &life;
    }
};
}

