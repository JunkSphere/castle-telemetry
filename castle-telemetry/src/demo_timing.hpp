#pragma once
#include <cstdint>
#include <string>
#include <string_view>

namespace ct::demo {
// Match Studio's demo/timing.rs. Only observe rows actually emitted by the
// writer, after deduplication. A context switch may retain an extra clock.
class Timing {
    static constexpr std::string_view events[]={
        "visual_tree", "screen_tree", "display_tree", "display_text", "attack_tree",
        "camera_state", "player_name", "call_enter", "call_exit",
    };
    bool compact_,anchored_=false;
    uint32_t context_=0;
    uint64_t tick_=0;

    bool omit(std::string_view event,uint32_t context,uint64_t tick,uint64_t qpc) {
        if(anchored_&&context_==context&&tick_==tick){
            for(auto name:events)if(event==name)return true;
        }
        if(qpc){
            context_=context;
            tick_=tick;
            anchored_=true;
        }else if(event=="tick_end")anchored_=false;
        return false;
    }
public:
    Timing(bool demo,bool compact,bool paranoid):compact_(demo&&compact&&!paranoid){}

    void describe(std::string& header) const {
        if(!compact_)return;
        header+=R"(,"demo_conversion":{"version":1,"purpose":"playback","derived":true,"event_timing_omitted":[)";
        for(auto name:events){
            if(header.back()!='[')header+=',';
            header+='"';
            header+=name;
            header+='"';
        }
        header+="]}";
    }

    void append_clock(std::string& row,const char* event,uint32_t context,uint64_t tick,
                      uint64_t qpc,bool valid_tick) {
        if(compact_&&valid_tick&&omit(event,context,tick,qpc))return;
        row+=",\"qpc\":";
        row+=std::to_string(qpc);
    }
};
}
