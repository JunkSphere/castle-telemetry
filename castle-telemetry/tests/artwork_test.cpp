// Compile from the DLL project with the test-only shim on the include path.
// g++ -std=c++17 -Ibuild -Itests/artwork_mock tests/artwork_test.cpp src/artwork.cpp -o artwork-test
#include "../src/artwork.hpp"
#include "ct_release.h"
#include <cassert>
#include <cstring>
#include <iostream>
static std::wstring chosen;
static int calls=0;
static bool digest(const wchar_t* path,char* hash){
    chosen=path;++calls;std::memset(hash,'a'+tick,64);hash[64]=0;return true;
}
int main(){
    std::wstring root=L"C:\\Program Files (x86)\\Steam\\steamapps\\common\\CastleCrashers\\";
    auto plugins=root+L"plugins\\",dir=root+L"data",levels=dir+L"\\levels";
    tree[dir]={{L"levels",16},{L"game",16},{L"unrelated",16},{L"MAIN.pak",128}};
    tree[levels]={{L"level14.PAK",128},{L"Mod X",16},{L"Another",16},{L"link",16|1024},{L"Level86.PAK",128}};
    tree[dir+L"\\game"]={{L"map.pak",128},{L"mapsoulfly.PAK",128},{L"player.pak",128},{L"fx.pak",128}};
    tree[levels+L"\\Mod X"]={{L"c_level5.pak",128},{L"level14.pak",128},{L"duplicate.pak",128}};
    tree[levels+L"\\Another"]={{L"duplicate.pak",128},{L"level86.pak",128}};
    // The writer records fingerprints independently of the update helper.
    for(bool installed:{false,true}){
        helper=installed?plugins+CT_ARTWORK_HELPER:std::wstring{};
        ct::Artwork raw(root);
        const int before=calls;
        for(auto key:{"main","player","fx","map","c_level5"}){
            assert(raw.observe(key,"",digest)==std::string(64,'b'));
            assert(raw.observe(key,"",digest).empty());
        }
        assert(calls==before+5);
    }
    assert(launched_count==0);
    ct::Artwork a(root);
    calls=0;
    assert(a.observe("C_LEVEL5","../c_level5/c_level5.swf",digest)==std::string(64,'b'));
    assert(chosen==levels+L"\\Mod X\\c_level5.pak");
    assert(a.observe("C_LEVEL5","",digest).empty()&&calls==1);
    ++tick;
    assert(a.observe("c_level5","",digest)==std::string(64,'c')&&calls==2);
    assert(a.observe("level14","../Mod X/level14/level14.swf",digest)==std::string(64,'c'));
    assert(chosen==levels+L"\\Mod X\\level14.pak");
    assert(a.observe("level86","",digest)=="ambiguous");
    assert(a.observe("level86","../level86/level86.swf",digest)==std::string(64,'c'));
    assert(chosen==levels+L"\\Level86.PAK");
    assert(a.observe("level86","../level86/something_else.swf",digest)=="ambiguous");
    ++tick;
    assert(a.observe("level86","..\\Another\\level86\\level86.swf",digest)==std::string(64,'d'));
    assert(chosen==levels+L"\\Another\\level86.pak");
    assert(a.observe("map","",digest).size()==64&&chosen==dir+L"\\game\\map.pak");
    assert(a.observe("mapsoulfly","",digest).size()==64&&chosen==dir+L"\\game\\mapsoulfly.PAK");
    assert(a.observe("duplicate","../duplicate/duplicate.swf",digest)=="ambiguous");
    assert(a.observe("missing","../../outside",digest)=="missing");
    assert(a.observe("missing","",digest).empty());
    assert(a.observe("../c_level5","",digest)=="missing");
    assert(launched_count==0);
    const auto game=L"castle.exe";
    const auto portable=plugins+L"castle-telemetry-v" CT_RELEASE_VERSION L".dll";
    auto module=portable;
    auto check=[&](const wchar_t* host,unsigned expected){
        ct::check_updates_at_start(module,host);
        assert(!helper_locked&&launched_count==expected);
    };
    // Only the Studio preference opts in to a startup update check.
    helper=plugins+CT_ARTWORK_HELPER;
    check(game,0);
    marker_attr=FILE_ATTRIBUTE_NORMAL;
    const auto suffix=L"\\CastleTelemetryStudio\\game-update-check.enabled";
    for(auto invalid : {L"relative",L"C:relative",L"\\rooted",L"\\\\server\\user",L"1:\\invalid",L"C:\\dir:stream"}){
        local_app_data=invalid;
        update_marker=local_app_data+suffix;
        check(game,0);
    }
    local_app_data=L"d:\\Users\\Test User\\AppData\\Local";
    update_marker=local_app_data+suffix;
    for(auto attr : {INVALID_FILE_ATTRIBUTES,FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_DIRECTORY}){
        marker_attr=attr;
        check(game,0);
    }
    marker_attr=FILE_ATTRIBUTE_NORMAL;
    check(L"other.exe",0);
    helper.clear();
    check(game,0);
    for (auto other : {L"castle-telemetry-art.exe", L"castle-telemetry-art-v0.0.1.exe"}) {
        helper=plugins+other;
        check(game,0);
    }
    helper=plugins+CT_ARTWORK_HELPER;
    for(auto attr : {FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_DIRECTORY}){
        helper_attr=attr;
        check(game,0);
    }
    helper_attr=FILE_ATTRIBUTE_NORMAL;
    check(L"CASTLE.EXE",1);
    assert(launched==L"\""+helper+L"\" --check-updates");
    local_app_data+=L"\\";
    check(game,2);
    // Startup notifications alone must never opt anyone into exit caching.
    closed_log=root+L"telemetry-logs\\telemetry-20261216T104500-1-2.cctlog";
    auto cache=[&](const wchar_t* host,unsigned expected){
        ct::cache_art_on_exit(module,host,closed_log);
        assert(!helper_locked&&launched_count==expected&&handles_closed==expected*2);
    };
    cache(game,2);
    // Removing the marker stops checks on the next game launch.
    marker_attr=INVALID_FILE_ATTRIBUTES;
    check(game,2);
    cache_marker=local_app_data+L"CastleTelemetryStudio\\cache-art-on-exit.json";
    for(auto attr : {INVALID_FILE_ATTRIBUTES,FILE_ATTRIBUTE_DIRECTORY,FILE_ATTRIBUTE_REPARSE_POINT}){
        cache_attr=attr;
        cache(game,2);
    }
    cache_attr=FILE_ATTRIBUTE_NORMAL;
    check(game,2);
    cache(L"other.exe",2);
    for(auto attr : {INVALID_FILE_ATTRIBUTES,FILE_ATTRIBUTE_DIRECTORY,FILE_ATTRIBUTE_REPARSE_POINT}){
        log_attr=attr;
        cache(game,2);
        log_attr=FILE_ATTRIBUTE_NORMAL;
        helper_attr=attr;
        cache(game,2);
        helper_attr=FILE_ATTRIBUTE_NORMAL;
    }
    helper=plugins+L"castle-telemetry-art-v0.0.1.exe";
    cache(game,2);
    helper=plugins+CT_ARTWORK_HELPER;
    const auto good=closed_log;
    for(auto invalid : {L"relative.cctlog",L"C:relative.cctlog",L"C:\\run.txt",L"C:\\run\" --bad \"x.cctlog"}){
        closed_log=invalid;
        cache(game,2);
    }
    closed_log=good;
    launch_ok=false;
    cache(game,2);
    launch_ok=true;
    cache(L"CASTLE.EXE",3);
    assert(launched==L"\""+helper+L"\" --cache-on-exit \""+good+L"\"");
    cache_attr=INVALID_FILE_ATTRIBUTES;
    cache(game,3);
    // Setup and portable copies can coexist only with their own helper.
    marker_attr=cache_attr=FILE_ATTRIBUTE_NORMAL;
    module=plugins+L"castle-telemetry.dll";
    check(game,3); // no fallback to the versioned helper in plugins
    const auto home=root+L"CastleTelemetry";
    helper=home+L"\\castle-telemetry-art.exe";
    check(game,3); // missing parent
    tree[home]={};
    check(game,3); // missing version resource
    original_name=CT_ARTWORK_HELPER;
    file_version=L"0.0.1";
    check(game,3);
    file_version=CT_RELEASE_VERSION;
    original_name=L"another-program.exe";
    cache(game,3);
    original_name=CT_ARTWORK_HELPER;
    helper_attr=FILE_ATTRIBUTE_REPARSE_POINT;
    check(game,3);
    helper_attr=FILE_ATTRIBUTE_NORMAL;
    check(game,4);
    cache(game,5);
    module=portable;
    check(game,5);
    module=plugins+L"castle-telemetry-v0.0.1.dll";
    helper=plugins+CT_ARTWORK_HELPER;
    cache(game,5);
    std::cout<<"Native fingerprint, startup update and opt-in cache checks passed.\n";
}

