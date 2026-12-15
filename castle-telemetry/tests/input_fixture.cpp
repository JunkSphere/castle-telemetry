#include "../src/inputs.hpp"
#include <cstring>
struct Buffer {const unsigned char* data;unsigned size;};
static bool copy(void* p,ct::Addr a,void* out,size_t n) {auto& b=*static_cast<Buffer*>(p);if(a<0x1000000||uint64_t(a-0x1000000)+n>b.size)return false;memcpy(out,b.data+a-0x1000000,n);return true;}
extern "C" int evaluate(const unsigned char* bytes,unsigned size,unsigned key) {Buffer b{bytes,size};ct::Memory m{&b,copy};bool down=false;return ct::input_key(m,0x1000000,key,down)?int(down):-1;}
