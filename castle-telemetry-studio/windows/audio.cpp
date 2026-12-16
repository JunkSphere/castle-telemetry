// Small Windows output backend. XAudio receives only SHA-256 checked, local
// resource pack pages. Every buffer stays allocated until its voice is destroyed.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <xaudio2.h>
#include <stdint.h>
#include <string.h>
struct Source {
    IXAudio2SourceVoice* voice;
    Source* next;
    XAUDIO2_BUFFER audio;
    XAUDIO2_BUFFER_WMA packets;
    uint64_t id,asset;
    float gain,pan;
    unsigned channels;
    bool loop;
};
struct Device {
    HMODULE dll;
    IXAudio2* engine;
    IXAudio2MasteringVoice* master;
    Source* voices;
    float playback_rate;
    bool com;
};
static void remove_source(Source** at){
    Source* s=*at;
    *at=s->next;
    if(s->voice)s->voice->DestroyVoice();
    HeapFree(GetProcessHeap(),0,s);
}
extern "C" void ct_audio_close(Device* d){
    if(!d)return;
    while(d->voices)remove_source(&d->voices);
    if(d->master)d->master->DestroyVoice();
    if(d->engine)d->engine->Release();
    if(d->dll)FreeLibrary(d->dll);
    if(d->com)CoUninitialize();
    HeapFree(GetProcessHeap(),0,d);
}
extern "C" Device* ct_audio_open(){
    Device* d=(Device*)HeapAlloc(GetProcessHeap(),HEAP_ZERO_MEMORY,sizeof(Device));
    if(!d)return nullptr;
    d->playback_rate=1.f;
    d->com=SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
    d->dll=LoadLibraryExW(L"xaudio2_9.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    using Create=HRESULT (WINAPI*)(IXAudio2**,UINT32,XAUDIO2_PROCESSOR);
    auto create=d->dll?(Create)GetProcAddress(d->dll,"XAudio2Create"):nullptr;
    if(!create||FAILED(create(&d->engine,0,XAUDIO2_DEFAULT_PROCESSOR))||
        FAILED(d->engine->CreateMasteringVoice(&d->master,2))){
        ct_audio_close(d);return nullptr;
    }
    return d;
}
static void update_mix(Device* d,Source* s){
    const float l=s->pan>0?1-s->pan:1, r=s->pan<0?1+s->pan:1;
    const float mono[]={l,r},stereo[]={l,0,0,r};
    s->voice->SetVolume(s->gain);
    s->voice->SetOutputMatrix(d->master,s->channels,2,s->channels==1?mono:stereo);
}
extern "C" void ct_audio_pump(Device* d,float gain,float rate){
    if(!d)return;
    // Change the source sample clock directly. Studio reserves asset 0
    // for standalone previews, which always use the original sample rate.
    if(!(rate>=0.25f && rate<=8.f))rate=1.f;
    const bool changed=rate!=d->playback_rate;
    d->playback_rate=rate;
    d->master->SetVolume(gain);
    for(Source** at=&d->voices;*at;){
        Source* s=*at;
        if(changed && s->asset)s->voice->SetFrequencyRatio(rate);
        XAUDIO2_VOICE_STATE state{};
        s->voice->GetState(&state,XAUDIO2_VOICE_NOSAMPLESPLAYED);
        if(!state.BuffersQueued){
            if(!s->loop||FAILED(s->voice->SubmitSourceBuffer(&s->audio,s->packets.PacketCount?&s->packets:nullptr))){
                remove_source(at);continue;
            }
        }
        at=&s->next;
    }
}
// 0 clears everything. The game stores handles only for looping effects.
// One-shot voices may overlap, even on the same script Sound instance.
extern "C" void ct_audio_control(Device* d,uint64_t id,int action,float x){
    if(!d)return;
    for(Source** at=&d->voices;*at;){
        Source* s=*at;
        if(!action){remove_source(at);continue;}
        // Studio's per-asset mute must include one-shots, even when a
        // subsequent request has reused this script object for another clip.
        if(action==4){
            if(id && id==s->asset){remove_source(at);continue;}
            at=&s->next;
            continue;
        }
        if(id==s->id&&(s->loop||id==0)){
            if(action==1){remove_source(at);continue;}
            if(action==2)s->gain=x;
            if(action==3)s->pan=x;
            update_mix(d,s);
        }
        at=&s->next;
    }
}
extern "C" int ct_audio_start(Device* d,uint64_t id,const uint8_t* format,const uint8_t* data,
                           unsigned bytes,const uint32_t* packets,unsigned n,float volume,float pan,int loop,uint64_t asset){
    if(!d||!bytes||!format||!data||(n&&!packets))return -1;
    WAVEFORMATEX fmt{};
    static_assert(sizeof(fmt)==18,"WAVEFORMATEX packing");
    memcpy(&fmt,format,18);
    if(n==0 && (fmt.wFormatTag!=WAVE_FORMAT_PCM || fmt.nBlockAlign==0 ||
        bytes%fmt.nBlockAlign!=0 || fmt.wBitsPerSample!=16))return -1;
    if(n!=0 && fmt.wFormatTag!=0x0161)return -1;
    Source* s=(Source*)HeapAlloc(GetProcessHeap(),HEAP_ZERO_MEMORY,sizeof(Source)+size_t(n)*4+bytes);
    if(!s)return -2;
    auto dp=(uint32_t*)(s+1);
    auto samples=(uint8_t*)(dp+n);
    if(n)memcpy(dp,packets,size_t(n)*4);
    memcpy(samples,data,bytes);
    s->audio.AudioBytes=bytes;s->audio.pAudioData=samples;
    s->audio.Flags=XAUDIO2_END_OF_STREAM;
    s->packets.PacketCount=n;s->packets.pDecodedPacketCumulativeBytes=dp;
    s->gain=volume;s->pan=pan;s->channels=fmt.nChannels;s->loop=loop!=0;s->id=id;s->asset=asset;
    HRESULT hr=d->engine->CreateSourceVoice(&s->voice,&fmt,0,asset?8.f:1.f);
    if(SUCCEEDED(hr) && asset && d->playback_rate!=1.f)
        hr=s->voice->SetFrequencyRatio(d->playback_rate);
    if(SUCCEEDED(hr)){
        update_mix(d,s);
        hr=s->voice->SubmitSourceBuffer(&s->audio,s->packets.PacketCount?&s->packets:nullptr);
        if(SUCCEEDED(hr))hr=s->voice->Start();
    }
    if(FAILED(hr)){remove_source(&s);return (int)hr;}
    s->next=d->voices;d->voices=s;
    return 0;
}
