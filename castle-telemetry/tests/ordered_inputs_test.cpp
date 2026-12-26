#include "../src/ordered_inputs.hpp"
#include "../src/captured.hpp"
#include <cassert>
#include <type_traits>

using namespace ct;
static_assert(std::is_trivial<QueryReport>::value);
static_assert(sizeof(QueryReport)<=24*sizeof(Captured));

static std::string encode(const OrderedInputs& ordered,unsigned count) {
    QueryReport report{};
    ordered.detach(report);
    std::string json;
    append_input_trace(json,report,count);
    return json;
}
int main(){
    OrderedInputs ordered;
    unsigned scans=0,slot=1;
    auto read=[&](QueryBindings& m){
        ++scans;
        m.uids[0]=11;m.uids[1]=22;
        m.bind(8,slot);m.bind(8,slot); // Two actions on the same player.
        m.bind(9,1);m.bind(9,2);m.bind(9,1); // A shared binding stays ambiguous.
        m.bind(10,3); // No known UID.
        return true;
    };
    ordered.record(true,8,true,true,true,read);
    ordered.record(true,8,true,false,true,read);
    assert(scans==1);
    slot=2;ordered.cached=false; // Remap during the same tick.
    ordered.record(true,8,true,true,true,read);
    assert(scans==2);
    assert(encode(ordered,3)==R"(,"query_trace":[{"ordinal":1,"code":8,"returned":true,"slot":1,"uid":11},{"ordinal":2,"code":8,"returned":false,"slot":1,"uid":11},{"ordinal":3,"code":8,"returned":true,"slot":2,"uid":22}],"trace_truncated":false,"trace_omitted":0)");

    ordered.begin();
    assert(encode(ordered,0)==R"(,"query_trace":[],"trace_truncated":false,"trace_omitted":0)");
    ordered.record(true,9,true,false,true,read);
    ordered.record(true,10,false,false,true,read);
    ordered.record(false,-1,true,true,true,read);
    ordered.record(true,-1,false,false,true,read);
    ordered.record(false,-1,false,false,true,read);
    assert(encode(ordered,5)==R"(,"query_trace":[{"ordinal":1,"code":9,"returned":false},{"ordinal":2,"code":10,"returned":null},{"ordinal":3,"code":null,"returned":true},{"ordinal":4,"code":-1,"returned":null},{"ordinal":5,"code":null,"returned":null}],"trace_truncated":false,"trace_omitted":0)");

    // No setter observations. Refresh the bindings at each return and
    // never assign an owner after only a partial scan.
    ordered.begin();
    slot=1;
    ordered.record(true,8,true,true,false,read);
    slot=2;
    ordered.record(true,8,true,false,false,read);
    ordered.record(true,8,true,true,false,[&](QueryBindings& m){read(m);return false;});
    assert(ordered.rows[0].uid==11&&ordered.rows[1].uid==22&&!ordered.rows[2].uid);

    ordered.begin();
    InputBits summary{};
    scans=0;
    for(unsigned i=0;i<InputQueryLimit+2;++i){
        const bool down=i<InputQueryLimit;
        summary.observed(8,down);
        ordered.record(true,8,true,down,false,read);
    }
    assert(scans==InputQueryLimit&&ordered.used==InputQueryLimit);
    assert(summary.queries==InputQueryLimit+2&&!summary.invalid);
    assert(summary.queried_true[0]==128&&summary.queried_false[0]==128);
    auto text=encode(ordered,summary.queries);
    assert(text.find(R"("ordinal":128,"code":8,"returned":true)")!=std::string::npos);
    assert(text.find(R"("ordinal":129)")==std::string::npos);
    assert(text.find(R"("trace_truncated":true,"trace_omitted":2)")!=std::string::npos);
}
