// Feed the real recorder the same JSONL and binary bytes twice, with and
// without Demo mode. Studio's demo_writer_round_trip test checks both files.
#include "../src/log_sink.hpp"
#include "../src/demo_codec.hpp"
#include "../src/demo_timing.hpp"
#include <array>
#include <cstdio>
#include <fstream>
#include <iostream>
#include <string>

// Match Studio's timing vectors, including a missing tick on an unscoped call.
static bool reduced_timing(){
    using ct::demo::Timing;
    for(auto full:{Timing(false,true,false),Timing(true,false,false),Timing(true,true,true)}){
        std::string row;
        full.describe(row);
        full.append_clock(row,"tick_begin",1,1,5,true);
        full.append_clock(row,"call_enter",1,1,7,true);
        if(row!=R"(,"qpc":5,"qpc":7)")return false;
    }
    Timing reduced(true,true,false);
    std::string header;
    reduced.describe(header);
    if(header!=R"(,"demo_conversion":{"version":1,"purpose":"playback","derived":true,"event_timing_omitted":["visual_tree","screen_tree","display_tree","display_text","attack_tree","camera_state","player_name","call_enter","call_exit"]})")return false;
    auto clock=[&](const char* name,unsigned context,uint64_t tick,uint64_t qpc,bool valid=true){
        std::string row;
        reduced.append_clock(row,name,context,tick,qpc,valid);
        return row;
    };
    if(clock("display_tree",1,1,0)!=R"(,"qpc":0)"||clock("camera_state",1,1,5)!=R"(,"qpc":5)")return false;
    for(auto name:{"visual_tree","screen_tree","display_tree","display_text","attack_tree",
                   "camera_state","player_name","call_enter","call_exit"}){
        if(!clock(name,1,1,7).empty())return false;
    }
    for(auto name:{"entity","appearance","input_state","sound","tick_begin","tick_end","unknown"}){
        if(clock(name,1,1,9)!=R"(,"qpc":9)")return false;
    }
    return !clock("call_exit",1,1,10,false).empty()
        && !clock("visual_tree",2,1,11).empty()
        && !clock("visual_tree",1,2,12).empty()
        && !clock("tick_end",1,2,0).empty()
        && !clock("display_tree",1,2,13).empty();
}

// Independent bitwise reference checks unaligned input and every tail size.
static bool crc_boundaries(){
    if(ct::log_crc32(nullptr,0)!=0 || ct::log_crc32("123456789",9)!=0xcbf43926u)return false;
    std::array<unsigned char,272> data{};
    for(size_t i=0;i<data.size();++i)data[i]=static_cast<unsigned char>(i*53+17);
    for(size_t offset=0;offset<16;++offset){
        uint32_t crc=0xffffffffu;
        const auto p=data.data()+offset;
        for(size_t length=0;length<=256;++length){
            if(ct::log_crc32(p,length)!=~crc)return false;
            if(length==256)break;
            crc^=p[length];
            for(unsigned i=0;i<8;++i)crc=(crc&1)?(crc>>1)^0xedb88320u:crc>>1;
        }
    }
    return true;
}

// Mirror Studio's fixed vectors, including a backward clock and wraparound.
// The last digits of an incomplete number must stay literal.
static bool counter_columns(){
    using Bytes=ct::demo::Bytes;
    ct::CounterCodec counters;
    counters.prepare();
    Bytes encoded;
    auto encode=[&](const std::string& text){
        return counters.encode(Bytes(text.begin(),text.end()),encoded);
    };
    const std::string input=R"(, "event":"x","seq":1,"qpc":3,"tick":0,"qpc":2})";
    const char expected[]="\x02\x06\x01\x01\x02\x01\x00, \"event\":\"x\"\x02\x01\x03\x01}";
    if(!encode(input)||encoded!=Bytes(expected,expected+sizeof(expected)-1))return false;
    for(unsigned char marker:{1,2,3})if(encode(input+char(marker)))return false;
    const std::string tail=R"(,"seq":18446744073709551616,"qpc":01,"tick":-3,"tick":1.5,"seq":123)";
    if(encode(tail))return false;
    const std::string wrap=R"(,"seq":18446744073709551615,"seq":0)";
    const Bytes prefix={0,2,1,2,0,2,2};
    if(!encode(wrap+tail)||encoded.size()!=prefix.size()+tail.size()
       ||!std::equal(prefix.begin(),prefix.end(),encoded.begin())
       ||!std::equal(tail.begin(),tail.end(),encoded.begin()+prefix.size()))return false;
    return true;
}

// The multi-page fixture favours span prediction. Also give Studio a frame
// of timing events for which the column encoding should win decisively.
static bool timing_frame(const std::string& path){
    ct::LogSink sink;
    if(!sink.open(fopen((path+".counters").c_str(),"wb"),true))return false;
    for(unsigned i=0;i<6000;++i){
        const std::string row="{\"event\":\"clock\",\"seq\":"+std::to_string(i)
            +",\"qpc\":"+std::to_string(9870000000000ull+53*i)
            +",\"tick\":"+std::to_string(i/5)+"}\n";
        if(!sink.append(1,row.data(),row.size()))return false;
    }
    return sink.close();
}

// Repeated pages are interleaved by the recorder. Match like pages despite
// changes in event sequence, tick width, and node data.
static bool page_keys(){
    auto key=[](const std::string& event,int tick,int uid,int first){
        const std::string row="{\"event\":\""+event+"\",\"seq\":"+std::to_string(tick*100)
            +",\"tick\":"+std::to_string(tick)+(uid?",\"uid\":"+std::to_string(uid):"")
            +",\"first\":"+std::to_string(first)+",\"nodes\":\""+std::to_string(tick)+"\"}\n";
        return ct::demo::key(reinterpret_cast<const unsigned char*>(row.data()),row.size());
    };
    for(const std::string event:{"display_tree","screen_tree","visual_tree"}){
        const int uid=event=="visual_tree"?1021:0;
        const unsigned page=key(event,9,uid,26);
        if(page==key(event,9,uid,0)||page!=key(event,10,uid,26))return false;
    }
    return key("display_tree",9,0,26)!=key("screen_tree",9,0,26)
           &&key("visual_tree",9,1021,26)!=key("visual_tree",9,1022,26);
}

int main(int argc,char** argv) {
    if(!reduced_timing()){std::cerr<<"Reduced Demo timing mismatch\n";return 1;}
    if(!crc_boundaries()){std::cerr<<"CRC mismatch\n";return 1;}
    if(!counter_columns()){std::cerr<<"Counter encoding mismatch\n";return 1;}
    if(!page_keys()){std::cerr<<"Mismatched predicted tree page\n";return 1;}
    if(argc!=2){std::cerr<<"usage: demo_codec PATH (reads PATH.raw)\n";return 1;}
    const std::string path=argv[1];
    if(!timing_frame(path))return 1;
    std::ifstream input(path+".raw",std::ios::binary);
    std::ofstream rng(path+".rng",std::ios::binary);
    ct::LogSink demo,classic;
    if(!input||!rng||!demo.open(fopen((path+".cctlog").c_str(),"wb"),true)
       ||!classic.open(fopen((path+".classic").c_str(),"wb")))return 1;
    std::array<char,65533> bytes{};
    uint64_t raw=0,blocks=0;
    while(input.read(bytes.data(),bytes.size())||input.gcount()){
        const auto n=size_t(input.gcount());
        raw+=n;
        if(!demo.append(1,bytes.data(),n)||!classic.append(1,bytes.data(),n))return 1;
        // A second stream, including NULs and non-text. Do not transform it.
        const size_t count=128;
        for(size_t i=0;i<count;++i)bytes[i]=char((i*23+blocks)&255);
        if(!demo.append(2,bytes.data(),count)||!classic.append(2,bytes.data(),count)
           ||!rng.write(bytes.data(),count))return 1;
        if(++blocks%25==0&&(!demo.flush()||!classic.flush()))return 1;
    }
    rng.close();
    if(!input.eof()||!raw||!rng||!demo.close()||!classic.close())return 1;
    // written() excludes the 32-byte end marker.
    std::cout<<"Gameplay bytes "<<raw<<", classic "<<classic.written()+32
             <<", demo "<<demo.written()+32<<'\n';
    return demo.written()>classic.written();
}
