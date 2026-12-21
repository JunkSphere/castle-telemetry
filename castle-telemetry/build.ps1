param([Parameter(Mandatory=$true)][string]$LlvmMingw)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cc = Join-Path $LlvmMingw 'bin/i686-w64-mingw32-clang.exe'
$cxx = Join-Path $LlvmMingw 'bin/i686-w64-mingw32-clang++.exe'
New-Item -ItemType Directory -Force build,bin,plugins | Out-Null
$studio = Join-Path $PSScriptRoot '../castle-telemetry-studio'
$manifest = Get-Content (Join-Path $studio 'Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$') { throw "Invalid release version" }
$version = $Matches[1]
$numbers = $version.Replace('.', ',') + ',0'
$helper = @(
    ('#define CT_RELEASE_VERSION L"' + $version + '"')
    '#define CT_ARTWORK_HELPER L"castle-telemetry-art-v" CT_RELEASE_VERSION L".exe"'
)
Set-Content -Path build/ct_release.h -Value $helper -Encoding ASCII
$resource = Get-Content (Join-Path $studio 'windows/version.rc.in') -Raw
$resource = $resource.Replace('@NUMBERS@',$numbers).Replace('@VERSION@',$version).Replace('@TYPE@','0x2L')
$resource = $resource.Replace('@COMPONENT@','Plugin').Replace('@EXT@','dll').Replace('@STEM@','castle-telemetry')
Set-Content -Path build/plugin.rc -Value $resource -Encoding ASCII
& (Join-Path $LlvmMingw 'bin/i686-w64-mingw32-windres.exe') -O coff -i build/plugin.rc -o build/plugin-version.o
if ($LASTEXITCODE -ne 0) { throw 'Windows resource compilation failed' }
$flags = @('-Ibuild','-O2' ,'-g','-fms-extensions','-D_WIN32_WINNT=0x0602','-DWIN32_LEAN_AND_MEAN','-DNOMINMAX','-Wall','-Wextra')
$cSources = @('src/safe_read.c','third_party/minhook/src/buffer.c','third_party/minhook/src/hook.c','third_party/minhook/src/trampoline.c','third_party/minhook/src/hde/hde32.c','third_party/zstd/zstd.c')
foreach ($s in $cSources) {
    $o = 'build/' + [IO.Path]::GetFileNameWithoutExtension($s) + '.o'
    & $cc @flags -c $s -o $o
    if ($LASTEXITCODE -ne 0) { throw "Compilation failed: $s" }
}
foreach ($s in @('src/observer.cpp','src/worker.cpp','src/proxy.cpp','src/rng.cpp','src/shutdown.cpp','src/log_sink.cpp','src/artwork.cpp')) {
    $o = 'build/' + [IO.Path]::GetFileNameWithoutExtension($s) + '.o'
    & $cxx @flags -std=c++17 -c $s -o $o
    if ($LASTEXITCODE -ne 0) { throw "Compilation failed: $s" }
}
$objects = @('safe_read','buffer','hook','trampoline','hde32','observer','worker','proxy','rng','shutdown','log_sink','artwork','zstd','plugin-version') | ForEach-Object { 'build/' + $_ + '.o' }
& $cxx -shared -static -g @objects src/dinput8.def '-Wl,--kill-at' '-Wl,--dynamicbase' '-Wl,--nxcompat' '-Wl,-Map,bin/dinput8.map' -lbcrypt -lole32 -lversion -o bin/dinput8.dll
if ($LASTEXITCODE -ne 0) { throw 'Link failed' }
& (Join-Path $LlvmMingw 'bin/llvm-objcopy.exe') --only-keep-debug bin/dinput8.dll bin/dinput8.dll.debug
if ($LASTEXITCODE -ne 0) { throw 'Debug extraction failed' }
& (Join-Path $LlvmMingw 'bin/llvm-strip.exe') --strip-debug bin/dinput8.dll
if ($LASTEXITCODE -ne 0) { throw 'Debug stripping failed' }
Copy-Item bin/dinput8.dll "plugins/castle-telemetry-v$version.dll" -Force
Copy-Item castle-telemetry.ini plugins/castle-telemetry.ini -Force
Get-FileHash "plugins/castle-telemetry-v$version.dll" -Algorithm SHA256

& $cxx @flags -std=c++17 -c tools/proxy_smoke.cpp -o build/proxy_smoke.o
if ($LASTEXITCODE -ne 0) { throw 'Smoke test compilation failed' }
& $cxx -static -municode build/proxy_smoke.o -ldxguid -o bin/proxy_smoke.exe
if ($LASTEXITCODE -ne 0) { throw 'Smoke test link failed' }
