# Native player and sound evidence in 0.6.18

The supported Steam executable SHA-256 is recorded in src/profile.hpp. No game PAK is patched. No getter is invoked by the observer.

## Display names

MAIN frame 2, f_FirstTimeInitPlayers, writes hud1 through hud4 with player_num, port and active. f_SpawnPlayer links its first four slots to those HUD objects. MAIN sprite 280 frame 5 writes gamertag before assigning both text fields. The non-console script branch supplies a generic placeholder. Lobby frame 1 writes overlayN.textstuff.gamertag.gamertag.text. Native registration associates GetLocalGamerTag with ID 161 and GetPlayerGamerTag with ID 192. The existing script dispatch observes a result only if a slot is attributable on an active tick. A local index is a zero-based controller port, and can differ from a zero-based online player index. Slot IDs are one-based in the recording.

The player_name event carries slot, observed port if known, source, byte-preserving name and string_status. Input and Positions look up names within the current tick. They omit truncated strings, conflicting numeric suffixes and missing labels. UTF-8 is decoded where valid.

## Multiplayer ping

On the verified Steam profile, the recorder follows the same online-session checks as IsNetGame and reads the values used by GetPlayerPing at the end of a gameplay tick. It maps the session list by the one-based player slot, independently of controller port and name capture. No network function is called and no connection identifier is logged. A slot can share a peer with another player.

A local player without a peer gets the game's zero. Remote peers must have received a ping reply. Missing, unready or invalid readings are null. The game smooths the measured round trip and may expose a value overridden by another plug-in. This is the recording machine's perspective. The source for each tick is the game, with no dependency on a plug-in, configuration file or script query.

## Sound evidence

Relative to the supplied image base, native Sound dispatch begins at RVA 0x11e440 and its vtable pointer is at 0x1ced24. Entry reads the VM, method ID, argument count, arguments and result from the same six-argument thiscall layout as the verified Key dispatcher. The function returns with ret 0x18 at 0x11e646. Separate entry, attach, start and return signatures are checked at run time.

The registered IDs for start and stop are 40 and 41. ID 65 attaches a sound, assigning the 16-bit intern ID at offset 0xc2 and setting the attachment byte at 0xc0. Dispatch IDs 68 and 69 modify pan at 0xcc and gain at 0xc8 respectively. The handler stores the active looping handle at 0xc4. The start helper at RVA 0x11e3b0 checks for attachment, passes the clip ID and loop flag to the mixer and reads gain and pan. A loop argument above one requests looping. This is a request observation and does not measure actual speaker output.

The MovieClip method table at RVA 0x11b8a0 routes IDs 55, 56, 60, 61 and 62 through PlayMusic, RegisterMusic, StopMusic, UnregisterMusic and ClearAllMusic respectively. The file writer associates the observed numeric music ID with its registered path within the same recording context. Clearing or unregistering music affects only that context. It resolves validated flat game audio names under the executable’s data/sounds and data/music folders and caches SHA-256 values during that recording. Native paths bypassing these dispatchers may be missing. Controls outside observed simulation ticks remain unscoped.

The sound event carries action, sound_object, parent_call, asset, sha256, track, typed arguments and the available attachment, gain, pan and previous handle. The event order in a tick is the gameplay log sequence. The playback backend reads only matching verified resource pages. No recording-supplied filename is opened by Studio.

With sound capture enabled, the recorder matches the exact VM method name `FadeOut` and emits `music_fade_out` at dispatch. The separate visual method `f_FadeOut` does not qualify. The first two typed arguments are preserved when present. The track is null because the first argument is a fade parameter. The optional second argument does not request looping. The event records a request only. Its argument has no verified time unit or gain curve. Studio shows the parameter and leaves earlier recordings unchanged.

## Tests

Run the portable player_names_test and sound_test alongside the other C++ tests. See the Windows guide for a live test. The Studio build now compiles windows/audio.cpp using cl for MSVC or x86_64-w64-mingw32-clang++ for LLVM-MinGW. CXX overrides that choice. Resource pack source builds need matching local assets or the packaging option --without-packs.
