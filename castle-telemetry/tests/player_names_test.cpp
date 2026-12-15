#include "../src/player_names.hpp"
#include <cassert>
using namespace ct;
int main(){
    PlayerKeys k{};k.player=1;k.port=2;
    int ports[]={0,2,1,8,5};
    auto get=[&](unsigned slot,unsigned prop){return Value{0,Int,prop==1?slot:prop==2?unsigned(ports[slot]):1,ReadStatus::Ok};};
    auto lookup=[&](unsigned slot){return read_hud(slot,slot,k,3,get);};
    for(unsigned i=1;i<=4;i++){assert(slot_for_port(ports[i],lookup)==i);}
    assert(!slot_for_port(0,lookup)&&!slot_for_port(3,lookup));
    ports[4]=2;assert(!slot_for_port(2,lookup));
    assert(!read_hud(1,3,k,3,get).valid);
    assert(!read_hud(3,0,k,3,get).active);
    assert(!slot_for_port(8,[&](unsigned i){auto h=lookup(i);h.active=false;return h;}));
    assert(!usable_player_text("Gamertag",true)&&!usable_player_text("MMMMMMMMMMMMMMM",true));
    assert(usable_player_text("Gamertag",false)&&usable_player_text("Two (1)",true));
}
