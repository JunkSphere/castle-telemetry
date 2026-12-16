#include "../src/sound.hpp"
#include <cassert>
using namespace ct;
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
}
