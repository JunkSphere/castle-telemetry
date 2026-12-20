#include "log_sink.hpp"
#ifdef CT_SYSTEM_ZSTD
#include <zstd.h>
#else
#include "../third_party/zstd/zstd.h"
#endif
#include "demo_codec.hpp"
#include <algorithm>
#include <cstring>
#include <new>

namespace ct {
uint32_t log_crc32(const void* data,size_t length) {
    // Same IEEE CRC as older recordings. Table k advances a byte through
    // k more zero bytes, so each eight-byte group uses independent lookups.
    // Byte indexing works at every offset and does not assume host endianness.
    static const auto table=[] {
        struct Table {uint32_t values[8][256];} t{};
        for(uint32_t i=0;i<256;++i){
            uint32_t x=i;
            for(auto& row:t.values){
                for(unsigned b=0;b<8;++b)x=(x>>1)^((0u-(x&1u))&0xedb88320u);
                row[i]=x;
            }
        }
        return t;
    }();
    const auto& t=table.values;
    auto p=static_cast<const unsigned char*>(data);
    uint32_t crc=0xffffffffu;
    for(;length>=8;p+=8,length-=8){
        crc=t[7][(crc^p[0])&255] ^ t[6][((crc>>8)^p[1])&255] ^
            t[5][((crc>>16)^p[2])&255] ^ t[4][(crc>>24)^p[3]] ^
            t[3][p[4]] ^ t[2][p[5]] ^ t[1][p[6]] ^ t[0][p[7]];
    }
    for(size_t i=0;i<length;++i)crc=t[0][(crc^p[i])&255]^(crc>>8);
    return ~crc;
}
static void put32(unsigned char* out,uint32_t n){for(unsigned i=0;i<4;++i)out[i]=uint8_t(n>>(i*8));}
static void put64(unsigned char* out,uint64_t n){for(unsigned i=0;i<8;++i)out[i]=uint8_t(n>>(i*8));}
LogSink::~LogSink(){close();}
bool LogSink::open(FILE* file,bool demo) {
    if(file_||!file){if(file)fclose(file);return false;}
    demo_=demo;
    counters_ready_=false;
    file_=file;failed_=false;sequence_=0;written_=16;
    compressor_=ZSTD_createCCtx();
    if(!compressor_){failed_=true;return false;}
    try {
        for(auto& buffer:pending_)buffer.reserve(FrameLimit);
        compressed_.resize(ZSTD_compressBound(FrameLimit));
    } catch(const std::bad_alloc&) {failed_=true;return false;}
    // Prediction is optional, never lose a recording for lack of scratch space.
    if(demo_){
        try {
            predicted_.reserve(FrameLimit);
            candidate_.resize(compressed_.size());
        } catch(const std::bad_alloc&) {demo_=false;}
    }
    if(demo_){
        try {
            counters_.prepare();
            counters_ready_=true;
            artwork_.prepare(FrameLimit);
        } catch(const std::bad_alloc&) {} // Keep whichever predictors are ready.
    }
    const unsigned char header[16]={'C','C','T','L','O','G','0','1',1,0,0,0,16,0,0,0};
    if(fwrite(header,1,sizeof(header),file_)!=sizeof(header))failed_=true;
    return !failed_;
}
bool LogSink::frame(unsigned stream) {
    auto& raw=pending_[stream-1];if(raw.empty())return !failed_;
    if(!good())return false;
    size_t n=ZSTD_compressCCtx(static_cast<ZSTD_CCtx*>(compressor_),compressed_.data(),compressed_.size(),raw.data(),raw.size(),2);
    if(ZSTD_isError(n)){failed_=true;return false;}
    unsigned codec=n<raw.size()?1:0;
    if(!codec)n=raw.size();
    if(demo_&&stream==1){
        // Keep the earlier encoding on ties or compression failure. Reuse
        // the loser's buffer, so an extra candidate costs no frame allocation.
        auto consider=[&](unsigned kind){
            const size_t alt=ZSTD_compressCCtx(static_cast<ZSTD_CCtx*>(compressor_),
                candidate_.data(),candidate_.size(),predicted_.data(),predicted_.size(),2);
            if(!ZSTD_isError(alt)&&alt<n){
                compressed_.swap(candidate_);
                n=alt;
                codec=kind;
            }
        };
        if(demo::predict(raw,predicted_))consider(2);
        size_t body_offset=0;
        if(counters_ready_&&counters_.encode(raw,predicted_,&body_offset)){
            consider(3);
            if(artwork_.encode(predicted_,body_offset))consider(4);
        }
    }
    const void* data=codec?compressed_.data():raw.data();
    unsigned char h[32]{};put32(h,stream);put32(h+4,codec);put32(h+8,uint32_t(raw.size()));put32(h+12,uint32_t(n));
    put64(h+16,++sequence_);put32(h+24,log_crc32(raw.data(),raw.size()));
    if(fwrite(h,1,sizeof(h),file_)!=sizeof(h)||fwrite(data,1,n,file_)!=n)failed_=true;
    if(!failed_)written_+=sizeof(h)+n;
    raw.clear();return !failed_;
}
bool LogSink::append(unsigned stream,const void* data,size_t length) {
    if(!good()||stream<1||stream>2)return false;
    auto& buffer=pending_[stream-1];auto p=static_cast<const unsigned char*>(data);
    while(length) {
        size_t n=std::min(length,size_t(FrameLimit)-buffer.size());
        buffer.insert(buffer.end(),p,p+n);p+=n;length-=n;
        if(buffer.size()==FrameLimit&&!frame(stream))return false;
    }
    return true;
}
bool LogSink::flush() {
    if(!good())return false;
    if(!frame(1)||!frame(2))return false;
    if(fflush(file_))failed_=true;
    return !failed_;
}
bool LogSink::close() {
    if(file_) {
        if(!failed_&&flush()) {
            unsigned char end[32]{};put64(end+16,++sequence_);
            if(fwrite(end,1,sizeof(end),file_)!=sizeof(end))failed_=true;
        }
        if(fclose(file_))failed_=true;
        file_=nullptr;
    }
    if(compressor_){ZSTD_freeCCtx(static_cast<ZSTD_CCtx*>(compressor_));compressor_=nullptr;}
    return !failed_;
}
}
