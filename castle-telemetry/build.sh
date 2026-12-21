#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
: "${LLVM_MINGW:?Set LLVM_MINGW to the LLVM-MinGW installation directory}"
CC="$LLVM_MINGW/bin/i686-w64-mingw32-clang"
CXX="$LLVM_MINGW/bin/i686-w64-mingw32-clang++"
mkdir -p build bin plugins
studio=../castle-telemetry-studio
version=$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9]+\.[0-9]+\.[0-9]+)"[[:space:]]*$/\1/p' "$studio/Cargo.toml" | head -n 1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid release version" >&2; exit 1; }
printf '#define CT_RELEASE_VERSION L"%s"\n#define CT_ARTWORK_HELPER L"castle-telemetry-art-v" CT_RELEASE_VERSION L".exe"\n' "$version" >build/ct_release.h
numbers=$(printf '%s' "$version" | tr . ,)
sed -e "s/@NUMBERS@/$numbers,0/g" -e "s/@VERSION@/$version/g" \
    -e 's/@TYPE@/0x2L/g;s/@COMPONENT@/Plugin/g;s/@EXT@/dll/g;s/@STEM@/castle-telemetry/g' \
    "$studio/windows/version.rc.in" >build/plugin.rc
"$LLVM_MINGW/bin/i686-w64-mingw32-windres" -O coff -i build/plugin.rc -o build/plugin-version.o
CFLAGS=(-Ibuild -O2 -g -fms-extensions -D_WIN32_WINNT=0x0602 -DWIN32_LEAN_AND_MEAN -DNOMINMAX -Wall -Wextra)
for source in src/safe_read.c third_party/minhook/src/buffer.c third_party/minhook/src/hook.c third_party/minhook/src/trampoline.c third_party/minhook/src/hde/hde32.c third_party/zstd/zstd.c; do
    "$CC" "${CFLAGS[@]}" -c "$source" -o "build/$(basename "${source%.c}").o"
done
for source in src/observer.cpp src/worker.cpp src/proxy.cpp src/rng.cpp src/shutdown.cpp src/log_sink.cpp src/artwork.cpp; do
    "$CXX" "${CFLAGS[@]}" -std=c++17 -c "$source" -o "build/$(basename "${source%.cpp}").o"
done
"$CXX" -shared -static -g build/{safe_read,buffer,hook,trampoline,hde32,observer,worker,proxy,rng,shutdown,log_sink,artwork,zstd,plugin-version}.o src/dinput8.def -Wl,--kill-at -Wl,--dynamicbase -Wl,--nxcompat -Wl,-Map,bin/dinput8.map -lbcrypt -lole32 -lversion -o bin/dinput8.dll
"$LLVM_MINGW/bin/llvm-objcopy" --only-keep-debug bin/dinput8.dll bin/dinput8.dll.debug
"$LLVM_MINGW/bin/llvm-strip" --strip-debug bin/dinput8.dll
cp bin/dinput8.dll "plugins/castle-telemetry-v$version.dll"
cp castle-telemetry.ini plugins/castle-telemetry.ini
sha256sum "plugins/castle-telemetry-v$version.dll"

"$CXX" "${CFLAGS[@]}" -std=c++17 -c tools/proxy_smoke.cpp -o build/proxy_smoke.o
"$CXX" -static -municode build/proxy_smoke.o -ldxguid -o bin/proxy_smoke.exe
