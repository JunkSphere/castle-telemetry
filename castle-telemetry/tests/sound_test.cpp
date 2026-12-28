#include "../src/sound.hpp"
#include "../src/captured.hpp"
#include "../src/json_quote.hpp"
#include <cassert>
#include <map>
using namespace ct;
namespace {
// Supply the writer's Windows event and worker dependencies without opening files.
struct Event {
    uint32_t context=1,flags=0,object=0,cookie=0,index=0,count=0;
    uint64_t parent_call=0;
    char name[64]{};
    Captured values[5]{};
};
std::string num(uint64_t n){return std::to_string(n);}
std::string addr(Addr n){return quoted(num(n).c_str());}
std::string value(const Captured& v){
    if(v.type==String)return quoted(v.text);
    if(v.type==Bool)return v.bits?"true":"false";
    return num(v.bits);
}
static bool hash_file(const wchar_t*,char digest[65]){
    std::memset(digest,'a',64);digest[64]=0;
    return true;
}
#include "../src/audio_writer.inc"

void fade_writer_checks(){
    assert(music_fade_out("FadeOut"));
    for(auto name:{"f_FadeOut","fadeOut","FadeOutExtra","FadeIn",""})
        assert(!music_fade_out(name));

    // A real track may have the same number as the first fade argument.
    Event reg{};
    reg.index=0x38;std::strcpy(reg.name,music_op(reg.index));reg.count=2;
    reg.values[0].type=Int;reg.values[0].bits=100;reg.values[0].status=uint8_t(ReadStatus::Ok);
    reg.values[1].type=String;reg.values[1].status=uint8_t(ReadStatus::Ok);
    reg.values[1].string_status=1;std::strcpy(reg.values[1].text,"music/test.wav");
    encode_audio(reg);
    Event start{};
    start.index=0x37;std::strcpy(start.name,music_op(start.index));start.count=1;
    start.values[0]=reg.values[0];
    const auto original=encode_audio(start);
    assert(original.find(R"("track":100,)")!=std::string::npos);
    assert(original.find(R"("asset":"music/test.wav")")!=std::string::npos);

    // Independent contexts can register the same number and retire it in either order.
    Event other=start;
    other.context=2;
    const auto missing=encode_audio(other);
    assert(missing.find(R"("asset":"","sha256":null,"track":100)")!=std::string::npos);
    reg.context=2;
    std::strcpy(reg.values[1].text,"music/other.wav");
    for(unsigned id:{0x3du,0x3eu}){
        encode_audio(reg);
        assert(encode_audio(other).find(R"("asset":"music/other.wav")")!=std::string::npos);
        assert(encode_audio(start)==original);
        Event retire=other;
        retire.index=id;std::strcpy(retire.name,music_op(id));
        if(id==0x3e)retire.count=0;
        encode_audio(retire);
        assert(encode_audio(other)==missing);
        assert(encode_audio(start)==original);
    }

    Event fade{};
    std::strcpy(fade.name,FadeOutAction);fade.values[0]=reg.values[0];
    fade.values[1].type=Bool;fade.values[1].bits=1;fade.values[1].status=uint8_t(ReadStatus::Ok);
    // A resolved name takes precedence even if its ID collides with a
    // registration, unregistration or clear operation in another VM.
    for(unsigned id:{0x7fffu,0x38u,0x3du,0x3eu}){
        fade.index=id;
        for(unsigned count:{1u,2u}){
            fade.count=count;
            const auto row=encode_audio(fade);
            assert(row.find(R"("action":"music_fade_out")")!=std::string::npos);
            assert(row.find(R"("asset":"","sha256":null,"track":null)")!=std::string::npos);
            assert(row.find(count==1?R"("args":[100])":R"("args":[100,true])")!=std::string::npos);
            assert(row.find("\"attached\"")==std::string::npos);
            assert(encode_audio(start)==original);
        }
    }
}
}
int main(){
    assert(audio_path("sound_Block1.WAV",false)=="sounds/sound_block1.xma");
    assert(audio_path("music/NG90433.wav",true)=="music/ng90433.xma");
    assert(audio_path("sounds\\PDAGAMES\\effect.WAV",false)=="sounds/pdagames/effect.xma");
    assert(audio_path("PDAGAMES/effect.xma",false)=="sounds/pdagames/effect.xma");
    assert(audio_path("PDAGAMES/effect.xma",true).empty());
    for(auto x:{"pdagames/../clip.wav","pdagames/extra/clip.xma","sounds/pdagames/.xma","pdagames//name.xma"})
        assert(audio_path(x,false).empty());
    for(auto x:{"../../foo.wav","x/y.wav","C:\\hidden.wav","sounds/../x.wav","\\\\host\\x.wav","test.txt","foo.wav:alt"})
        assert(audio_path(x,false).empty());
    assert(!sound_op(0x41)&&!music_op(0x40));
    assert(!strcmp(sound_op(40),"start")&&!strcmp(music_op(55),"music_start"));
    fade_writer_checks();
}
