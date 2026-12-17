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
    // Worker-only table initialized once. No hashing or compression in hooks.
    static const auto table=[] {
        struct Table {uint32_t values[256];} t{};
        for(uint32_t i=0;i<256;++i){uint32_t x=i;for(unsigned b=0;b<8;++b)x=(x>>1)^((0-(x&1))&0xedb88320u);t.values[i]=x;}
        return t;
    }();
    auto p=static_cast<const unsigned char*>(data);uint32_t crc=0xffffffffu;
    for(size_t i=0;i<length;++i)crc=table.values[(crc^p[i])&255]^(crc>>8);
    return ~crc;
}
static void put32(unsigned char* out,uint32_t n){for(unsigned i=0;i<4;++i)out[i]=uint8_t(n>>(i*8));}
static void put64(unsigned char* out,uint64_t n){for(unsigned i=0;i<8;++i)out[i]=uint8_t(n>>(i*8));}
LogSink::~LogSink(){close();}
bool LogSink::open(FILE* file,bool demo) {
    if(file_||!file){if(file)fclose(file);return false;}
    demo_=demo;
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
    const unsigned char header[16]={'C','C','T','L','O','G','0','1',1,0,0,0,16,0,0,0};
    if(fwrite(header,1,sizeof(header),file_)!=sizeof(header))failed_=true;
    return !failed_;
}
bool LogSink::frame(unsigned stream) {
    auto& raw=pending_[stream-1];if(raw.empty())return !failed_;
    if(!good())return false;
    size_t n=ZSTD_compressCCtx(static_cast<ZSTD_CCtx*>(compressor_),compressed_.data(),compressed_.size(),raw.data(),raw.size(),2);
    if(ZSTD_isError(n)){failed_=true;return false;}
    bool packed=n<raw.size();const void* data=packed?compressed_.data():raw.data();if(!packed)n=raw.size();
    unsigned codec=packed?1:0;
    if(demo_&&stream==1&&demo::predict(raw,predicted_)){
        // Keep the classic frame on ties, expansion, or compression failure.
        const size_t alt=ZSTD_compressCCtx(static_cast<ZSTD_CCtx*>(compressor_),candidate_.data(),candidate_.size(),predicted_.data(),predicted_.size(),2);
        if(!ZSTD_isError(alt)&&alt<n){data=candidate_.data();n=alt;codec=2;}
    }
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
