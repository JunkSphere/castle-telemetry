#pragma once
#include "inputs.hpp"
#include <string>

namespace ct {
// These records are copied with the existing key_queries event. The array
// index is the zero-based return order. No allocation on the game thread.
constexpr unsigned InputQueryLimit=128;
struct InputQuery {
    uint64_t uid;
    int32_t code;
    uint8_t slot;
    bool have_code,have_result,down;
};
struct QueryReport {
    uint32_t masks[10];
    unsigned used;
    InputQuery rows[InputQueryLimit];
};

// This map describes bindings, not the caller of Key.isDown. Repeated bindings
// on one player are fine. A second player sharing the code is ambiguous.
struct QueryBindings {
    uint8_t slots[151]{};
    uint64_t uids[4]{};
    bool complete=false;
    void bind(int32_t code,unsigned slot) {
        if(code<1||code>150||slot<1||slot>4)return;
        auto& old=slots[code];
        old=old&&old!=slot?255:uint8_t(slot);
    }
    void identify(InputQuery& row) const {
        if(!complete||!row.have_code||row.code<1||row.code>150)return;
        const unsigned slot=slots[row.code];
        if(slot<1||slot>4||!uids[slot-1])return;
        row.slot=uint8_t(slot);
        row.uid=uids[slot-1];
    }
};
struct OrderedInputs {
    InputQuery rows[InputQueryLimit]{};
    unsigned used=0;
    QueryBindings bindings{};
    bool cached=false;
    void begin(){used=0;cached=false;}
    template<class Read> void record(bool have_code,int32_t code,bool have_result,bool down,
                                    bool can_cache,Read read) {
        if(used>=InputQueryLimit)return;
        auto& row=rows[used++];
        row={0,code,0,have_code,have_result,down};
        if(!have_code||code<1||code>150)return;
        if(!cached||!can_cache) {
            bindings={};
            bindings.complete=read(bindings);
            cached=can_cache;
        }
        bindings.identify(row);
    }
    void detach(QueryReport& report) const {
        report.used=used;
        for(unsigned i=0;i<used;++i)report.rows[i]=rows[i];
    }
};
inline void append_input_trace(std::string& json,const QueryReport& report,uint64_t total){
    json+=",\"query_trace\":[";
    for(unsigned i=0;i<report.used;++i){
        const auto& row=report.rows[i];
        if(i)json+=',';
        json+="{\"ordinal\":"+std::to_string(i+1)+",\"code\":";
        json+=row.have_code?std::to_string(row.code):"null";
        json+=",\"returned\":";
        json+=row.have_result?(row.down?"true":"false"):"null";
        if(row.slot&&row.uid)
            json+=",\"slot\":"+std::to_string(row.slot)+",\"uid\":"+std::to_string(row.uid);
        json+='}';
    }
    const auto omitted=total>report.used?total-report.used:0;
    json+="],\"trace_truncated\":";
    json+=omitted?"true":"false";
    json+=",\"trace_omitted\":"+std::to_string(omitted);
}
}
