#pragma once
#include <cstdint>
#include <cstddef>
#include <cstdio>
#include <vector>
#include "counter_codec.hpp"
#include "art_codec.hpp"

namespace ct {
// CCTLOG01: independently compressed, bounded frames containing two lossless
// logical streams. Only the writer thread uses this class; never game callbacks.
class LogSink {
    FILE* file_=nullptr;
    void* compressor_=nullptr;
    std::vector<unsigned char> pending_[2],compressed_,predicted_,candidate_;
    CounterCodec counters_;
    ArtCodec artwork_;
    uint64_t sequence_=0,written_=0;
    bool failed_=false,demo_=false,counters_ready_=false;
    bool frame(unsigned stream);
public:
    static constexpr uint32_t FrameLimit=1024*1024;
    LogSink()=default;
    LogSink(const LogSink&)=delete;
    LogSink& operator=(const LogSink&)=delete;
    ~LogSink();
    // Takes ownership of file, even when initialization fails.
    bool open(FILE* file,bool demo=false);
    bool append(unsigned stream,const void* data,size_t size);
    bool flush();
    bool close();
    uint64_t written()const{return written_;}
    bool good()const{return file_&&!failed_;}
};
uint32_t log_crc32(const void* data,size_t length);
}
