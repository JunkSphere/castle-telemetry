#include <windows.h>
#include <stdint.h>
#include <string.h>
// Recovery is scoped to our copy, never to a call into the game.
static int filter(DWORD c) {
    return (c==EXCEPTION_ACCESS_VIOLATION || c==EXCEPTION_IN_PAGE_ERROR)
        ? EXCEPTION_EXECUTE_HANDLER : EXCEPTION_CONTINUE_SEARCH;
}
int ct_safe_read(uint32_t a,void* dst,size_t n) {
    if(a<0x10000u || n>UINT32_MAX-a) return 0;
    __try { memcpy(dst,(const void*)(uintptr_t)a,n);return 1; }
    __except(filter(GetExceptionCode())) {return 0;}
}
int ct_safe_string(uint32_t a,char* dst,unsigned n) {
    if(!n)return 0;dst[0]=0;
    if(a<0x10000u || n>UINT32_MAX-a)return 0;
    __try {
        for(unsigned i=0;i<n-1;++i) {
            char c=*(const volatile char*)(uintptr_t)(a+i);dst[i]=c;
            if(!c)return 1;
        }
        dst[n-1]=0;return 2; // bounded, explicitly truncated
    } __except(filter(GetExceptionCode())) {dst[0]=0;return 0;}
}
