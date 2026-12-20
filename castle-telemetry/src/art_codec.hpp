#pragma once
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

// Codec 4 extends a completed codec 3 block. The counters stay byte-for-byte
// intact. Only complete lowercase hex fields in its literal body are eligible.
namespace ct {
class ArtCodec {
    using Bytes=std::vector<unsigned char>;
    static constexpr size_t NodeBytes=44;
    static constexpr size_t MaxNodes=28;
    static constexpr size_t MaxColours=1024;
    Bytes scratch_;

    static bool unhex(const unsigned char* src,unsigned char* dst,size_t length) {
        static constexpr auto hex=[]{
            std::array<unsigned char,256> t{};
            for(auto& x:t)x=255;
            for(unsigned i=0;i<16;++i)t["0123456789abcdef"[i]]=static_cast<unsigned char>(i);
            return t;
        }();
        unsigned check=0;
        for(size_t i=0;i<length;++i){
            const unsigned hi=hex[src[2*i]],lo=hex[src[2*i+1]];
            check|=hi|lo;
            dst[i]=static_cast<unsigned char>((hi<<4)|lo);
        }
        return check<16;
    }

    static void put(unsigned char*& dst,size_t n) {
        while(n>=128){*dst++=static_cast<unsigned char>(n|128);n>>=7;}
        *dst++=static_cast<unsigned char>(n);
    }
public:
    // Hex takes two characters per byte. Half the scratch fits every possible
    // node, the other half every possible colour sample in a live frame.
    void prepare(size_t frame_limit){scratch_.resize(frame_limit);}

    // The caller has already considered codec 3. This may consume its scratch
    // buffer even if no codec 4 candidate is produced.
    bool encode(Bytes& block,size_t body_offset) {
        if(block.size()>scratch_.size()||body_offset>=block.size())return false;
        auto* body=block.data()+body_offset;
        auto* end=block.data()+block.size();
        if(memchr(body,4,end-body)||memchr(body,5,end-body))return false;

        const size_t capacity=scratch_.size()/(2*NodeBytes);
        auto* parents=scratch_.data();
        auto* middle=parents+2*capacity;
        auto* life=middle+38*capacity;
        auto* colours=life+4*capacity;
        size_t count=0,colour_bytes=0;
        uint16_t previous=0;
        unsigned char page[NodeBytes*MaxNodes];
        static_assert(sizeof(page)>=MaxColours);

        // Each marker is shorter than its field. Compact toward the front
        // without touching any bytes still to be examined.
        auto* write=body;
        auto* literal=body;
        for(auto* next=body;end-next>=11;){
            auto* p=static_cast<unsigned char*>(memchr(next,',',size_t(end-next)));
            if(!p||end-p<11)break;
            next=p+1;
            const bool nodes=p[2]=='n'&&!memcmp(p,",\"nodes\":\"",10);
            if(!nodes&&(p[2]!='c'||end-p<13||memcmp(p,",\"colours\":\"",12)))continue;
            auto* hex=p+(nodes?10:12);
            const size_t limit=nodes?sizeof(page):MaxColours;
            const size_t scan=std::min<size_t>(size_t(end-hex),2*limit+1);
            auto* quote=static_cast<unsigned char*>(memchr(hex,'"',scan));
            if(!quote||(quote-hex)%2)continue;
            const size_t bytes=size_t(quote-hex)/2;
            if(nodes&&(!bytes||bytes%NodeBytes))continue;
            if(!unhex(hex,page,bytes))continue;

            if(nodes){
                for(size_t i=0;i<bytes;i+=NodeBytes){
                    const auto* node=page+i;
                    const uint16_t parent=uint16_t(node[0]|(uint16_t(node[1])<<8));
                    const uint16_t delta=uint16_t(parent-previous);
                    previous=parent;
                    parents[2*count]=uint8_t(delta);
                    parents[2*count+1]=uint8_t(delta>>8);
                    memcpy(middle+38*count,node+2,38);
                    memcpy(life+4*count,node+40,4);
                    ++count;
                }
            }else{
                memcpy(colours+colour_bytes,page,bytes);
                colour_bytes+=bytes;
            }
            memmove(write,literal,size_t(p-literal));
            write+=p-literal;
            *write++=nodes?4:5;
            put(write,bytes);
            literal=next=quote+1;
        }
        if(!count)return false;
        memmove(write,literal,size_t(end-literal));
        const size_t body_bytes=size_t(write-body)+size_t(end-literal);

        // Every column is below 1 MiB. The three final columns are empty
        // because live capture uses literal nodes only.
        auto width=[](size_t n){return 1u+(n>=128)+(n>=16384);};
        const size_t columns=NodeBytes*count+colour_bytes+
            width(2*count)+width(42*count)+width(colour_bytes)+3;
        if(columns+body_bytes>=size_t(end-body))return false;
        memmove(body+columns,body,body_bytes);
        write=body;
        put(write,2*count);
        memcpy(write,parents,2*count);write+=2*count;
        put(write,42*count);
        memcpy(write,middle,38*count);write+=38*count;
        memcpy(write,life,4*count);write+=4*count;
        put(write,colour_bytes);
        memcpy(write,colours,colour_bytes);write+=colour_bytes;
        memset(write,0,3);
        block.resize(body_offset+columns+body_bytes);
        return true;
    }
};
}
