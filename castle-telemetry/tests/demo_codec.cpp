// Feed the real recorder the same JSONL and binary bytes twice, with and
// without Demo mode. Studio's demo_writer_round_trip test checks both files.
#include "../src/log_sink.hpp"
#include "../src/demo_codec.hpp"
#include <array>
#include <cstdio>
#include <fstream>
#include <iostream>
#include <string>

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
    if(!page_keys()){std::cerr<<"Mismatched predicted tree page\n";return 1;}
    if(argc!=2){std::cerr<<"usage: demo_codec PATH (reads PATH.raw)\n";return 1;}
    const std::string path=argv[1];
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
