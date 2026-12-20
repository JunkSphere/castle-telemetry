#pragma once
#include <cstdint>
#include <cstring>
#include <vector>

// Codec 3, shared with Studio's container/delta.rs. Only the writer thread
// touches this scratch space. The three columns start over at each frame.
namespace ct {
class CounterCodec {
    using Bytes=std::vector<unsigned char>;
    // A normal MiB contains a few thousand counters. If a pathological frame
    // exhausts a column, leave the remaining counters in the literal body.
    static constexpr size_t ColumnLimit=64*1024;
    Bytes fields_[3];

    static void put(Bytes& out,uint64_t n) {
        while(n>=128){out.push_back(static_cast<unsigned char>(n|128));n>>=7;}
        out.push_back(static_cast<unsigned char>(n));
    }
public:
    void prepare(){for(auto& field:fields_)field.reserve(ColumnLimit);}

    // Only replace complete, canonical unsigned decimals. A split number,
    // leading zero, sign or overflow must round-trip without normalisation.
    bool encode(const Bytes& raw,Bytes& out,size_t* body_offset=nullptr) {
        if(raw.size()<16||memchr(raw.data(),1,raw.size())||
           memchr(raw.data(),2,raw.size())||memchr(raw.data(),3,raw.size()))return false;
        for(auto& field:fields_)field.clear();
        uint64_t last[3]{};
        size_t start=0;
        out.clear();
        const auto* data=raw.data();
        const auto* end=data+raw.size();
        for(const auto* next=data;end-next>=9;){
            auto* p=static_cast<const unsigned char*>(memchr(next,',',size_t(end-next)));
            if(!p||end-p<9)break;
            next=p+1;
            unsigned id;
            if(p[2]=='q'&&!memcmp(p,",\"qpc\":",7))id=0;
            else if(p[2]=='s'&&!memcmp(p,",\"seq\":",7))id=1;
            else if(p[2]=='t'&&!memcmp(p,",\"tick\":",8))id=2;
            else continue;
            auto& field=fields_[id];
            if(field.size()>ColumnLimit-10)continue;
            const auto* digits=p+(id==2?8:7);
            auto* q=digits;
            uint64_t value=0;
            while(q!=end&&*q>='0'&&*q<='9'){
                const unsigned d=*q-'0';
                if(value>UINT64_MAX/10||(value==UINT64_MAX/10&&d>UINT64_MAX%10))break;
                value=value*10+d;
                ++q;
            }
            if(q==end||q==digits||(*q!=','&&*q!='}')||(q-digits>1&&*digits=='0'))continue;
            const uint64_t change=value-last[id];
            put(field,(change<<1)^(uint64_t(0)-(change>>63)));
            last[id]=value;
            out.insert(out.end(),data+start,p);
            out.push_back(static_cast<unsigned char>(id+1));
            start=size_t(q-data);
            next=q;
        }
        if(!start)return false;
        out.insert(out.end(),data+start,end);
        size_t header=0;
        for(auto& field:fields_)header+=field.size()+1+(field.size()>=128)+(field.size()>=16384);
        if(out.size()+header>=raw.size())return false;
        const size_t body=out.size();
        out.resize(body+header);
        memmove(out.data()+header,out.data(),body);
        auto* dst=out.data();
        for(const auto& field:fields_){
            size_t n=field.size();
            while(n>=128){*dst++=static_cast<unsigned char>(n|128);n>>=7;}
            *dst++=static_cast<unsigned char>(n);
            if(!field.empty()){memcpy(dst,field.data(),field.size());dst+=field.size();}
        }
        if(body_offset)*body_offset=header;
        return true;
    }
};
}
