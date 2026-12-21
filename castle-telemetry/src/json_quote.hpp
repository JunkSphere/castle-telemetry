#pragma once
#include <cstdio>
#include <string>

namespace ct {
inline std::string quoted(const char* s) {
    // Game strings are byte strings. Escaping non-ASCII preserves bytes and always yields valid JSON.
    std::string r="\"";char b[8];
    for(const unsigned char* p=(const unsigned char*)s;*p;++p) {
        if(*p=='"'||*p=='\\'){r+='\\';r+=char(*p);}
        else if(*p<32||*p>=127){snprintf(b,sizeof(b),"\\u%04x",*p);r+=b;}
        else r+=char(*p);
    }return r+'"';
}
}
