// This runs only on the existing file writer. Game callbacks never open assets.
static std::wstring audio_data;
static bool hash_file(const wchar_t*,char[65]);
static std::string encode_audio(const Event& e){
    static std::map<std::string,std::string> digests;
    static std::map<uint32_t,std::map<int32_t,std::string>> registrations;
    const bool fade=!strcmp(e.name,FadeOutAction);
    const bool track=!fade&&music_op(e.index)!=nullptr;
    auto text=[](const Captured& s){return s.type==String&&s.string_status==1?std::string(s.text):std::string();};
    std::string asset=text(e.values[2]);
    int32_t number=0;
    const auto& arg=e.values[0];
    bool known=track&&e.count&&integer({0,arg.type,arg.bits,ReadStatus(arg.status)},number);
    if(track&&e.index==0x3e)registrations.erase(e.context);
    if(known){
        auto& music=registrations[e.context];
        if(e.index==0x38)music[number]=text(e.values[1]);
        auto it=music.find(number);if(it!=music.end())asset=it->second;
        if(e.index==0x3d)music.erase(number);
    }
    const std::string path=fade?std::string():audio_path(asset,track);
    std::string digest;
    if(!path.empty()){
        auto it=digests.find(path);
        if(it==digests.end()){
            const auto full=audio_data+std::wstring(path.begin(),path.end());
            char buf[65]{};
            bool ok=hash_file(full.c_str(),buf);
            it=digests.emplace(path,ok?std::string(buf):std::string()).first;
        }
        digest=it->second;
    }
    auto field=[&](unsigned i){return value(e.values[i]);};
    std::string s=",\"action\":"+quoted(e.name)+",\"sound_object\":"+addr(e.object)+",\"parent_call\":"+num(e.parent_call)
        +",\"asset\":"+quoted(asset.c_str())+",\"sha256\":"+(digest.empty()?"null":quoted(digest.c_str()))
        +",\"track\":"+(known?std::to_string(number):"null")+",\"args\":[";
    for(unsigned i=0;i<e.count;++i){if(i)s+=',';s+=field(i);}
    s+="]";
    if(!track&&!fade)s+=",\"attached\":"+std::string(!(e.flags&2)?"null":(e.flags&4)?"true":"false")+
        ",\"volume\":"+field(3)+",\"pan\":"+field(4)+",\"previous_handle\":"+((e.flags&2)?std::to_string(int16_t(e.cookie)):"null");
    return s;
}
