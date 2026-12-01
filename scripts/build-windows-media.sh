#!/usr/bin/env bash
# Compile the replaceable media backend for Tajo. Requires GNU make, NASM,
# pkg-config and x86_64-w64-mingw32 LLVM/MinGW (UCRT) on PATH.
set -euo pipefail
if [[ $# != 3 ]]; then
    printf 'Uso: bash %s DIR_FFMPEG DIR_OPENH264 DIR_DE_TRABAJO\n' "$0" >&2
    exit 2
fi
ffmpeg_source=$(realpath "$1")
openh264_source=$(realpath "$2")
mkdir -p "$3"
work=$(realpath "$3")
triplet=x86_64-w64-mingw32
jobs=${JOBS:-$(nproc)}
prefix="$work/openh264-prefix"
mkdir -p "$work/openh264" "$work/ffmpeg" "$prefix/lib/pkgconfig" "$work/runtime"
cp -a "$openh264_source/." "$work/openh264/"
make -C "$work/openh264" -j"$jobs" OS=mingw_nt ARCH=x86_64 BUILDTYPE=Release \
    CC="$triplet-clang" CXX="$triplet-clang++" AR=llvm-ar ASM=nasm libopenh264.a
make -C "$work/openh264" OS=mingw_nt ARCH=x86_64 PREFIX="$prefix" install-static
# Upstream's generated metadata assumes GCC. The LLVM C++ linker already
# adds the static libc++ selected by -static-libstdc++ below.
python3 -c 'from pathlib import Path; import sys; p = Path(sys.argv[1]); p.write_text(p.read_text().replace(" -lstdc++", ""))' "$prefix/lib/pkgconfig/openh264.pc"

cd "$work/ffmpeg"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
unset PKG_CONFIG_PATH
"$ffmpeg_source/configure" \
    --target-os=mingw32 --arch=x86_64 --enable-cross-compile --cross-prefix="$triplet-" \
    --cc="$triplet-clang" --cxx="$triplet-clang++" --ld="$triplet-clang++" \
    --ar=llvm-ar --ranlib=llvm-ranlib --nm=llvm-nm --strip=llvm-strip \
    --extra-ldflags='-static-libstdc++ -static-libgcc' --pkg-config=pkg-config --pkg-config-flags=--static \
    --disable-autodetect --disable-network --disable-doc --disable-debug --disable-ffplay \
    --disable-static --enable-shared --enable-libopenh264 \
    --disable-encoders --enable-encoder=libopenh264,aac,rawvideo,pcm_f32le,pcm_s16le,mpeg4 \
    --disable-outdevs --disable-indevs --enable-indev=lavfi \
    --disable-protocols --enable-protocol=file,pipe
make -j"$jobs" ffmpeg.exe ffprobe.exe
for binary in ffmpeg.exe ffprobe.exe libav*/*-[0-9]*.dll libsw*/*-[0-9]*.dll; do
    install -m755 "$binary" "$work/runtime/$(basename "$binary")"
done
file "$work/runtime/ffmpeg.exe" "$work/runtime/ffprobe.exe"
printf 'Motor compilado en %s\n' "$work/runtime"
