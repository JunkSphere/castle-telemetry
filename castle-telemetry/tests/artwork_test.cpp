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
    auto log=root+L"telemetry-logs\\telemetry-mock.cctlog";
    tree[dir]={{L"levels",16},{L"game",16},{L"unrelated",16},{L"MAIN.pak",128}};
    tree[levels]={{L"level14.PAK",128},{L"Mod X",16},{L"Another",16},{L"link",16|1024},{L"Level86.PAK",128}};
    tree[dir+L"\\game"]={{L"map.pak",128},{L"mapsoulfly.PAK",128},{L"player.pak",128},{L"fx.pak",128}};
    tree[levels+L"\\Mod X"]={{L"c_level5.pak",128},{L"level14.pak",128},{L"duplicate.pak",128}};
    tree[levels+L"\\Another"]={{L"duplicate.pak",128},{L"level86.pak",128}};
    auto raw_only=[&](){
        ct::Artwork raw;
        raw.configure(plugins,root,L"unused");
        assert(!raw.enabled());
        const int before=calls;
        for(auto key:{"main","player","fx","map","c_level5"}){
            assert(raw.observe(key,"",digest)==std::string(64,'b'));
            assert(raw.observe(key,"",digest).empty());
        }
        assert(calls==before+5);
        raw.finish(log,true,true);
        assert(launched_count==0);
    };
    helper=plugins+CT_ARTWORK_HELPER;
    raw_only(); // No INI.
    settings[L"auto_artwork"]=1;
    raw_only(); // Shipped legacy default is not an opt-in.
    settings[L"auto_artwork_on_exit"]=0;
    raw_only();
    settings[L"auto_artwork_on_exit"]=2;
    raw_only();
    settings.clear();
    settings[L"auto_artwork_on_exit"]=1;
    helper.clear();
    raw_only(); // Even a requested but missing helper must not lose evidence.
    // The wrong version and an old unnumbered helper must not be started.
    for (auto other : {L"castle-telemetry-art.exe", L"castle-telemetry-art-v0.0.1.exe"}) {
        helper=plugins+other;
        ct::Artwork mismatch;
        mismatch.configure(plugins,root,L"unused");
        assert(!mismatch.enabled());
    }
    helper=plugins+CT_ARTWORK_HELPER;
    ct::Artwork a;
    a.configure(plugins,root,L"unused");
    assert(a.enabled());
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
    a.finish(log,false,true);a.finish(log,true,false);assert(launched_count==0);
    a.finish(log,true,true);assert(launched_count==1);
    assert(launched==L"\""+helper+L"\" --finish \""+log+L"\"");
    const auto game=L"castle.exe";
    auto check=[&](const wchar_t* host,unsigned expected){
        ct::check_updates_at_start(plugins,host);
        assert(launched_count==expected);
    };
    // Only the Studio preference opts in. Recording and artwork can be off.
    settings.clear();
    helper=plugins+CT_ARTWORK_HELPER;
    check(game,1);
    marker_attr=FILE_ATTRIBUTE_NORMAL;
    const auto suffix=L"\\CastleTelemetryStudio\\game-update-check.enabled";
    for(auto invalid : {L"relative",L"C:relative",L"\\rooted",L"\\\\server\\user",L"1:\\invalid",L"C:\\dir:stream"}){
        local_app_data=invalid;
        update_marker=local_app_data+suffix;
        check(game,1);
    }
    local_app_data=L"d:\\Users\\Test User\\AppData\\Local";
    update_marker=local_app_data+suffix;
    for(auto attr : {INVALID_FILE_ATTRIBUTES,FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_DIRECTORY}){
        marker_attr=attr;
        check(game,1);
    }
    marker_attr=FILE_ATTRIBUTE_NORMAL;
    check(L"other.exe",1);
    helper.clear();
    check(game,1);
    helper=plugins+L"castle-telemetry-art-v0.0.1.exe";
    check(game,1);
    helper=plugins+CT_ARTWORK_HELPER;
    for(auto attr : {FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_DIRECTORY}){
        helper_attr=attr;
        check(game,1);
    }
    helper_attr=FILE_ATTRIBUTE_NORMAL;
    check(L"CASTLE.EXE",2);
    assert(launched==L"\""+helper+L"\" --check-updates");
    local_app_data+=L"\\";
    check(game,3);
    // Removing the marker stops checks on the next game launch.
    marker_attr=INVALID_FILE_ATTRIBUTES;
    check(game,3);
    std::cout<<"Native artwork and startup update worker mock checks passed.\n";
}

