#pragma once
#include "core.hpp"
#include <string>
namespace ct {
// Supplied PC build, native Sound object. Only valid for its own vtable dispatch.
struct SoundProperties{
    uint8_t attached,pad;uint16_t asset;int16_t handle;uint16_t pad2;uint32_t volume,pan;
};
static_assert(sizeof(SoundProperties)==16&&offsetof(SoundProperties,volume)==8);
inline const char* sound_op(unsigned id){
    switch(id){case 0x28:return "start";case 0x29:return "stop";case 0x44:return "pan";case 0x45:return "volume";default:return nullptr;}
}
inline const char* music_op(unsigned id){
    switch(id){
    case 0x37:return "music_start";case 0x38:return "music_register";case 0x3c:return "music_stop";
    case 0x3d:return "music_unregister";case 0x3e:return "music_clear";default:return nullptr;}
}
// The global music command is distinct from the fader clip's f_FadeOut.
// Match the resolved VM name, without assuming an unverified dispatch ID.
inline bool music_fade_out(const char* name){return !strcmp(name,"FadeOut");}
inline constexpr char FadeOutAction[]="music_fade_out";
// Allow the game audio folders and the named minigame sound bank only.
inline std::string audio_path(std::string name,bool music){
    for(char& c:name){if(c>='A'&&c<='Z')c=char(c-'A'+'a');if(c=='\\')c='/';}
    std::string dir=music?"music/":"sounds/";
    if(name.compare(0,dir.size(),dir)==0)name.erase(0,dir.size());
    if(!music&&name.compare(0,9,"pdagames/")==0) {
        dir+="pdagames/";
        name.erase(0,9);
    }
    if(name.size()<=4||name[0]=='.'||name.find("..")!=std::string::npos)return {};
    for(unsigned char c:name)if(!(c==' '||c=='_'||c=='-'||c=='.'||c=='('||c==')'||(c>='a'&&c<='z')||(c>='0'&&c<='9')))return {};
    std::string ext=name.substr(name.size()-4);
    if(ext!=".wav"&&ext!=".xma")return {};
    return dir+name.substr(0,name.size()-4)+".xma";
}
}
