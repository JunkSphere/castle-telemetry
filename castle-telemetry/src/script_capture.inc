// Included inside namespace ct by artwork.cpp. Only already-indexed MAIN
// and loaded movies reach this writer-side queue. Never pass a script name,
// a path from the recording, or a writable recording handle to the helper.
namespace {
constexpr size_t ScriptChunk=65536;
constexpr size_t ScriptHeader=3*64;
constexpr size_t ScriptPerMovie=16*1024*1024;
constexpr size_t ScriptPerLog=64*1024*1024;
constexpr size_t ScriptVersions=512;
constexpr DWORD ScriptNoGameplayBlock=20; // NO_GAMEPLAY_BLOCK in castle-telemetry-art.rs
bool script_hex(char c) {return (c>='0'&&c<='9')||(c>='a'&&c<='f');}
}

void ScriptCapture::request(const std::wstring& key,const std::wstring* path,const std::string& evidence) {
    if(limited_)return;
    Job* pending=nullptr;
    try {
        const bool limit=seen_.size()>=ScriptVersions;
        if(limit){
            if(seen_.count({key,evidence}))return;
            limited_=true; // Emit the limit once, not once per further scene change.
        }else if(!seen_.emplace(key,evidence).second)return;
        auto& job=jobs_.emplace_back();
        pending=&job;
        job.movie.assign(key.begin(),key.end());
        if(evidence.size()==64&&std::all_of(evidence.begin(),evidence.end(),script_hex))
            job.hash=evidence;
        if(limit){job.error="movie_limit";return;}
        if(!path||job.hash.empty()){
            job.error=evidence=="missing"?"missing":evidence=="ambiguous"?"ambiguous":"unreadable";
            return;
        }
        // Pin this version while queued, including across a later rename.
        // Don't block the game's own reads or a mod manager changing files.
        // The helper hashes the exact bytes it reads; a mismatch is a gap.
        job.source.value=CreateFileW(path->c_str(),GENERIC_READ,
            FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE,nullptr,OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
        BY_HANDLE_FILE_INFORMATION file{};
        if(!job.source||!GetFileInformationByHandle(job.source.value,&file)||
           file.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)||
           file.nFileSizeHigh||file.nFileSizeLow>32u*1024*1024){
            job.source.reset();
            job.error="unreadable";
        }
    }catch(const std::bad_alloc&){
        limited_=true;
        if(pending)pending->error="memory";
    }
}

bool ScriptCapture::launch(Job& job) {
    // Make only this child's three standard streams inheritable. In
    // particular, do not inherit unrelated handles from the game or mods.
    Handle output,errors;
    SECURITY_ATTRIBUTES sa{sizeof(SECURITY_ATTRIBUTES),nullptr,TRUE};
    if(!CreatePipe(&pipe_.value,&output.value,nullptr,ScriptChunk))return false;
    errors.value=CreateFileW(L"NUL",GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,&sa,
                             OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
    if(!errors||!SetHandleInformation(output.value,HANDLE_FLAG_INHERIT,HANDLE_FLAG_INHERIT)||
       !SetHandleInformation(job.source.value,HANDLE_FLAG_INHERIT,HANDLE_FLAG_INHERIT))return false;

    SIZE_T size=0;
    InitializeProcThreadAttributeList(nullptr,1,0,&size);
    if(!size)return false;
    std::vector<unsigned char> bytes(size);
    auto list=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(bytes.data());
    if(!InitializeProcThreadAttributeList(list,1,0,&size))return false;
    struct Cleanup {
        LPPROC_THREAD_ATTRIBUTE_LIST list;
        ~Cleanup(){DeleteProcThreadAttributeList(list);}
    } cleanup{list};
    HANDLE handles[]={job.source.value,output.value,errors.value};
    if(!UpdateProcThreadAttribute(list,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                                 handles,sizeof(handles),nullptr,nullptr))return false;
    STARTUPINFOEXW info{};
    info.StartupInfo.cb=sizeof(info);
    info.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput=job.source.value;
    info.StartupInfo.hStdOutput=output.value;
    info.StartupInfo.hStdError=errors.value;
    info.lpAttributeList=list;
    PROCESS_INFORMATION proc{};
    const auto mode=job.movie=="main"?L"--capture-main":L"--capture-scripts";
    if(!start_helper(module_,mode,info.StartupInfo,proc,EXTENDED_STARTUPINFO_PRESENT))
        return false;
    process_.value=proc.hProcess;
    CloseHandle(proc.hThread);
    job.source.reset();
    deadline_=GetTickCount64()+15000;
    return true;
}

void ScriptCapture::receive(Job& job) {
    if(GetTickCount64()>=deadline_){job.error="timeout";return;}
    // Bound the time away from gameplay and RNG rows. A helper can issue
    // more than one write, and may exit with bytes still in the pipe.
    char chunk[ScriptChunk];
    for(unsigned i=0;i<4;++i){
        DWORD available=0;
        if(!PeekNamedPipe(pipe_.value,nullptr,0,nullptr,&available,nullptr)){
            if(GetLastError()!=ERROR_BROKEN_PIPE){job.error="helper_failed";return;}
            DWORD status=0;
            const auto state=WaitForSingleObject(process_.value,0);
            if(state==WAIT_TIMEOUT)return;
            if(state!=WAIT_OBJECT_0||!GetExitCodeProcess(process_.value,&status))job.error="helper_failed";
            else if(status==ScriptNoGameplayBlock&&reply_.empty())job.error="gameplay_block_not_found";
            else if(status!=0)job.error="helper_failed";
            else if(reply_.size()<=ScriptHeader||reply_.size()%2)job.error="invalid_reply";
            else if(reply_.compare(0,64,job.hash)!=0)job.error="hash_mismatch";
            else {
                total_+=reply_.size();
                ready_=true;
            }
            return;
        }
        if(!available)return;
        DWORD got=0;
        if(!ReadFile(pipe_.value,chunk,std::min<DWORD>(available,ScriptChunk),&got,nullptr)||!got){
            job.error="helper_failed";return;
        }
        if(reply_.size()+got>ScriptPerMovie){job.error="too_large";return;}
        if(total_+reply_.size()+got>ScriptPerLog){job.error="archive_limit";return;}
        if(!std::all_of(chunk,chunk+got,script_hex)){job.error="invalid_reply";return;}
        reply_.append(chunk,got);
    }
}

void ScriptCapture::finish() {
    pipe_.reset();
    // Only our short-lived capture child can be cancelled, never the
    // independent update or artwork-cache helpers.
    if(process_&&WaitForSingleObject(process_.value,0)==WAIT_TIMEOUT)
        TerminateProcess(process_.value,ERROR_CANCELLED);
    process_.reset();
    std::string().swap(reply_);
    offset_=0;
    ready_=false;
    jobs_.pop_front();
}

bool ScriptCapture::poll(std::string& row,bool closing) {
    if(!pending())return false;
    auto& job=jobs_.front();
    try {
        if(!job.error&&!ready_){
            if(closing)job.error="incomplete";
            else if(total_+ScriptHeader>=ScriptPerLog)job.error="archive_limit";
            else if(!process_){
                if(!launch(job))job.error="helper_unavailable";
            }else receive(job);
        }
        if(!job.error&&!ready_)return false;
        const std::string fields=",\"movie\":"+quoted(job.movie.c_str())+
            ",\"sha256\":"+quoted(job.hash.c_str());
        if(job.error){
            row="{\"event\":\"script_gap\""+fields+",\"reason\":"+quoted(job.error)+"}\n";
            finish();
        }else{
            row="{\"event\":\"script_archive\""+fields+
                ",\"part\":"+std::to_string(offset_/ScriptChunk)+
                ",\"parts\":"+std::to_string((reply_.size()+ScriptChunk-1)/ScriptChunk)+
                ",\"data\":\""+reply_.substr(offset_,ScriptChunk)+"\"}\n";
            offset_+=ScriptChunk;
            if(offset_>=reply_.size())finish();
        }
        return true;
    }catch(const std::bad_alloc&){
        // A failed script capture must not stop the recording.
        if(job.error)finish();
        else {job.error="memory";std::string().swap(reply_);}
        return false;
    }
}
