#pragma once
#include <algorithm>
#include <cstdint>
#include <cstring>
#include <vector>

// Codec 2 preconditions gameplay before Zstandard. A prediction is only a
// candidate source of bytes. References are emitted for exact matches only,
// so neither field parsing nor the predictor itself is needed by the reader.
//
// Wire format after Zstandard decompression (bounded by raw frame length):
//   Front: unsigned LEB128 commands (length << 2 | kind), at most 4 bytes.
//   0 = take a literal span from the tail. Spans are stacked in reverse
//       order, but the bytes inside each span keep their original order.
//   1 = copy length bytes from the previous distance back in this frame.
//   2 = read another unsigned LEB128 before copying to adjust the distance
//       (1,2,3,4,... mean +1,-1,+2,-2,...). Initial distance is zero.
// References never overlap the output being written. Stop when the command
// cursor meets the literal stack. The header length and CRC always describe
// the original bytes, including bytes split across frame boundaries.
namespace ct::demo {
using Bytes=std::vector<unsigned char>;

inline void varint(Bytes& dst,size_t& cursor,size_t n){
    while(n>=128){dst[cursor++]=static_cast<unsigned char>(n|128);n>>=7;}
    dst[cursor++]=static_cast<unsigned char>(n);
}

// A small direct-mapped history per frame. A tree can span many pages.
// Match each page to its previous sample by event, UID (when present), and
// first node index. Hash collisions affect compression only, never accuracy.
inline unsigned key(const unsigned char* line,size_t length){
    unsigned hash=0;
    size_t i=0;
    for(;i<std::min(length,size_t(40))&&line[i]!=',';++i)
        hash=hash*31+line[i];
    const bool tree=i>=6&&!memcmp(line+i-6,"_tree\"",6);
    const size_t limit=std::min(length,size_t(256));
    for(;i+7<limit;++i){
        if(line[i]!=',')continue;
        if(!memcmp(line+i,",\"uid\":",7)){
            for(i+=7;i<limit&&line[i]>='0'&&line[i]<='9';++i)
                hash=hash*31+line[i];
            if(!tree)break;
        }
        if(tree&&i+9<limit&&!memcmp(line+i,",\"first\":",9)){
            unsigned first=0;
            for(i+=9;i<limit&&line[i]>='0'&&line[i]<='9';++i)
                first=first*10+(line[i]-'0');
            // Page indices are multiples of 26. Fold the high bits as well.
            hash^=(first*2654435761u)>>22;
            break;
        }
    }
    return hash%1024;
}

inline bool number(unsigned char c){return (c>='0'&&c<='9')||c=='.'||c=='-';}

inline bool predict(const Bytes& raw,Bytes& dst){
    struct Line{size_t start,end;};
    Line history[1024]{};
    size_t literal=0,distance=0;
    size_t cursor=0,tail=raw.size();
    dst.resize(raw.size());
    // Each varint needs at most four bytes at the 1 MiB frame limit.
    // If commands and literals can't fit, keep the existing classic frame.
    auto flush=[&](size_t end){
        if(end==literal)return true;
        if(cursor+4+(end-literal)>tail)return false;
        varint(dst,cursor,(end-literal)<<2);
        tail-=end-literal;
        memcpy(dst.data()+tail,raw.data()+literal,end-literal);
        return true;
    };
    for(size_t start=0;start<raw.size();){
        auto nl=static_cast<const unsigned char*>(memchr(raw.data()+start,'\n',raw.size()-start));
        const size_t end=nl?size_t(nl-raw.data()+1):raw.size();
        auto& slot=history[key(raw.data()+start,end-start)];
        const Line prev=slot;
        slot={start,end};
        size_t i=start,j=prev.start;
        start=end;
        while(i<end&&j<prev.end){
            const size_t from=i;
            while(i+8<=end&&j+8<=prev.end&&!memcmp(raw.data()+i,raw.data()+j,8)){i+=8;j+=8;}
            while(i<end&&j<prev.end&&raw[i]==raw[j]){++i;++j;}
            if(i-from>=6){
                if(!flush(from)||cursor+8>tail)return false;
                const size_t back=i-j;
                varint(dst,cursor,((i-from)<<2)|(back==distance?1:2));
                if(back!=distance){
                    varint(dst,cursor,back>distance?2*(back-distance)-1:2*(distance-back));
                    distance=back;
                }
                literal=i;
            }
            if(i==end||j==prev.end)break;
            // Realign after coordinates or counters change width. Each cursor
            // only moves forward. All skipped bytes are literal corrections.
            if(number(raw[i])||number(raw[j])){
                size_t a=i,b=j;
                while(a<end&&number(raw[a])&&a-i<24)++a;
                while(b<prev.end&&number(raw[b])&&b-j<24)++b;
                if(a<end&&b<prev.end&&raw[a]==raw[b]&&(raw[a]==','||raw[a]==']'||raw[a]=='}')){i=a;j=b;}
                else{++i;++j;}
            }else{++i;++j;}
        }
    }
    if(!distance||!flush(raw.size()))return false;
    memmove(dst.data()+cursor,dst.data()+tail,raw.size()-tail);
    dst.resize(cursor+raw.size()-tail);
    return true;
}
}
