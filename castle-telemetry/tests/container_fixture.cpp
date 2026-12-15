#include "../src/log_sink.hpp"
#include <cstdio>
#include <vector>
#include <cstring>
// Host-side test driver for the exact DLL writer. Flush at deliberately awkward
// boundaries to exercise JSON lines and 128-byte RNG records spanning frames.
int main(int argc,char** argv) {
    if(argc!=4)return 2;
    FILE* a=fopen(argv[1],"rb");FILE* b=fopen(argv[2],"rb");FILE* out=fopen(argv[3],"wb");
    if(!a||!b||!out)return 3;
    ct::LogSink sink;if(!sink.open(out))return 4;
    unsigned char data[7919];unsigned rounds=0;
    for(;;) {
        auto na=fread(data,1,4093,a);if(na&&!sink.append(1,data,na))return 5;
        auto nb=fread(data,1,7919,b);if(nb&&!sink.append(2,data,nb))return 6;
        if(!na&&!nb)break;
        if(++rounds%5==0&&!sink.flush())return 7;
    }
    if(ferror(a)||ferror(b))return 8;fclose(a);fclose(b);
    return sink.close()?0:9;
}
