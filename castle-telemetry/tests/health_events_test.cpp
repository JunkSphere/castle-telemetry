#include "../src/health_events.hpp"
#include "../src/identity_cache.hpp"
#include <cassert>

using namespace ct;

static Value number(float value){
    Value v{0,Float,0,ReadStatus::Ok};
    std::memcpy(&v.bits,&value,sizeof(value));
    return v;
}
static Captured sample(Value value){
    Captured hp{};
    hp.type=value.type;hp.bits=value.bits;hp.status=uint8_t(value.status);
    return hp;
}
static HealthEvent heal(uint64_t uid,double hp,PotionCounts counts={}){
    HealthEvent event;
    event.present=true;event.slot=1;event.uid=uid;event.hp_before=hp;event.before=counts;
    return event;
}
static std::string encode(const HealthEvent& event){
    std::string json;
    append_health_event(json,event);
    return json;
}

static void missing_and_numeric_values(){
    HealthEvent unknown;
    assert(encode(unknown).empty());
    unknown.present=true;
    assert(encode(unknown)==R"(,"health_event":{"kind":"heal","cause":"unknown","slot":null,"uid":null,"source_uid":null,"item_type":null,"item_uid":null,"hp_before":null,"hp_after":null,"potions_before":null,"potions_after":null,"potions_used_before":null,"potions_used_after":null,"observed_potion_uses":null})");
    for(Value v:{Value{},Value{0,Int,0,ReadStatus::Fault},Value{0,Bool,1,ReadStatus::Ok},
                 number(INFINITY),number(NAN)}){
        assert(health_count(v)==-1);
        assert(std::isnan(health_number(sample(v))));
    }
    assert(health_count({0,Int,0,ReadStatus::Ok})==0);
    assert(health_count({0,Int,UINT32_MAX,ReadStatus::Ok})==-1);
    assert(health_count(number(5))==5);
    assert(health_count(number(1.25f))==-1);
    assert(health_count(number(2147483648.0f))==-1);
    assert(health_number(sample(number(1.25f)))==1.25);
}

static void same_tick_calls(){
    // Separate returns retain an intermediate zero even with no net HP loss.
    uint32_t uses=0;
    auto hit=heal(51,8.25,{0,0});
    hit.damage=true;hit.cause=HealthCause::Attack;hit.source_uid=71;
    pickup_health(hit,2,45,true,77);
    finish_health(hit,sample({0,Int,0,ReadStatus::Ok}),{0,0},uses);
    auto food=heal(51,hit.hp_after);
    pickup_health(food,2,45,false,0);
    finish_health(food,sample(number(8.25f)),{},uses);
    assert(encode(hit)==R"(,"health_event":{"kind":"damage","cause":"attack","slot":1,"uid":51,"source_uid":71,"item_type":null,"item_uid":null,"hp_before":8.25,"hp_after":0,"potions_before":0,"potions_after":0,"potions_used_before":0,"potions_used_after":0,"observed_potion_uses":0})");
    assert(food.hp_before==0&&food.hp_after==8.25&&uses==0);
    assert(food.cause==HealthCause::Food&&food.item_uid==45&&food.item_type==2);
    assert(encode(food).find(R"("kind":"heal","cause":"food")")!=std::string::npos);

    auto capped=heal(51,100);
    pickup_health(capped,15,46,true,77);
    finish_health(capped,sample(number(100)),{},uses);
    assert(capped.hp_after==capped.hp_before&&capped.cause==HealthCause::Animal);
    assert(capped.source_uid==77&&capped.item_uid==46&&capped.item_type==15);
    assert(encode(capped).find(R"("cause":"animal_orb")")!=std::string::npos);
    for(int item:{1,8,14,29}){
        auto other=heal(51,100);
        pickup_health(other,item,47,false,0);
        assert(other.cause==HealthCause::Unknown&&other.item_type==item);
    }
}

static void scoped_potions(){
    uint32_t uses=0;
    for(auto mode:{HealthCause::Manual,HealthCause::Automatic}){
        PotionScope scope{51,9,{1,12},mode};
        auto event=heal(51,25,{0,13});
        assert(scope.match(event,9));
        finish_health(event,sample(number(50)),{0,13},uses);
        assert(event.cause==mode&&event.before.stock==1&&event.after.stock==0);
        assert(event.before.used==12&&event.after.used==13);
        assert(event.observed_uses==(mode==HealthCause::Manual?1u:2u));
        assert(encode(event).find(mode==HealthCause::Manual?"manual_potion":"automatic_potion")!=std::string::npos);
        auto repeat=heal(51,50,{0,13});
        assert(!scope.match(repeat,9));
        finish_health(repeat,sample(number(60)),{0,13},uses);
        assert(repeat.cause==HealthCause::Unknown&&repeat.observed_uses==event.observed_uses);
    }
    // A scope can witness consumption even if the game's cumulative count
    // is unavailable. Saturate rather than wrap the independent count.
    PotionScope last{51,10,{2,-1},HealthCause::Manual};
    auto event=heal(51,60,{1,-1});
    assert(last.match(event,10));
    uses=UINT32_MAX;
    finish_health(event,{}, {1,-1},uses);
    assert(uses==UINT32_MAX&&std::isnan(event.hp_after));
    assert(encode(event).find(R"("potions_used_after":null,"observed_potion_uses":4294967295)")!=std::string::npos);
}

static void mod_counter_is_independent(){
    // A mod may carry a tally from earlier levels, update it before the
    // heal, or leave it unchanged on some potion paths.
    uint32_t uses=0;
    for(int tally:{0,24}){
        PotionScope scope{51,7,{3,tally},HealthCause::Manual};
        auto event=heal(51,25,{2,tally});
        assert(scope.match(event,7));
        finish_health(event,sample(number(50)),{2,tally},uses);
        assert(event.before.used==tally&&event.after.used==tally);
        assert(event.observed_uses==uses&&event.observed_uses!=unsigned(tally));
    }
    // A second direct heal can share the same update without spending again.
    PotionScope next{51,8,{2,24},HealthCause::Automatic};
    auto first=heal(51,0,{1,25});
    assert(next.match(first,8));
    finish_health(first,sample(number(25)),{1,25},uses);
    auto extra=heal(51,25,{1,25});
    assert(!next.match(extra,8));
    finish_health(extra,sample(number(50)),{1,25},uses);
    assert(uses==3&&extra.cause==HealthCause::Unknown&&extra.after.used==25);
}

static void unrelated_inventory_changes(){
    IdentityCache actors;
    std::atomic<uint64_t> serial{51};
    auto* actor=actors.observe(0x11000,42,serial,true,true);
    assert(actor&&actor->uid==51);
    actor->observed_potion_uses=4;
    PotionScope scope{actor->uid,9,{3,12},HealthCause::Automatic};
    // Same slot, new life. A scene transition or inventory drop alone
    // cannot explain a heal, including one on the very next tick.
    actor=actors.observe(0x11000,43,serial,true,true);
    assert(actor&&actor->uid==52&&actor->observed_potion_uses==0);
    auto fresh=heal(actor->uid,15,{2,13});
    assert(!scope.match(fresh,9));
    finish_health(fresh,sample(number(25)),{1,14},actor->observed_potion_uses);
    assert(fresh.cause==HealthCause::Unknown&&fresh.observed_uses==0);
    auto later=heal(51,25,{2,13});
    assert(!scope.match(later,10));
    auto damage=heal(51,25,{2,13});damage.damage=true;
    assert(!scope.match(damage,9));
    for(PotionCounts before:{PotionCounts{},PotionCounts{3,12},PotionCounts{1,14},PotionCounts{2,11}}){
        auto attempt=scope;
        auto event=heal(51,25,before);
        assert(!attempt.match(event,9)&&event.cause==HealthCause::Unknown);
        // A failed first match must not be reused to explain a later heal.
        event.before={2,13};
        assert(!attempt.match(event,9));
    }
    for(int stock:{-1,0}){
        auto missing=scope;missing.start.stock=stock;
        assert(!missing.match(later,9));
    }
    scope.mode=HealthCause::Unknown;
    assert(!scope.match(later,9));
}

int main(){
    missing_and_numeric_values();
    same_tick_calls();
    scoped_potions();
    mod_counter_is_independent();
    unrelated_inventory_changes();
}
