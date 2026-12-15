# Zstandard 1.5.7

Upstream: https://github.com/facebook/zstd/tree/v1.5.7

`zstd.c` was generated from the unmodified v1.5.7 sources with upstream
`build/single_file_libs/combine.py -r ../../lib -x legacy/zstd_legacy.h -o zstd.c zstd-in.c`.
`zstd.h` and `zstd_errors.h` are the corresponding upstream `lib/` headers. This distribution uses the BSD license in
`LICENSE`. Compression runs only in the telemetry writer, at level 1.

Source archive SHA-256:
`37d7284556b20954e56e1ca85b80226768902e2edabd3b649e9e72c0c9012ee3`.
