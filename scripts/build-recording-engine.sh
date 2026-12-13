#!/bin/sh
# Build the standalone macOS recording helper from unmodified FFmpeg sources.
set -eu
destination=$1
licenses=$2
version=8.1.4
archive="ffmpeg-$version.tar.xz"
digest=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$licenses"
cp "$0" "$licenses/build-recording-engine.sh"
curl -fsSL --retry 3 "https://ffmpeg.org/releases/$archive" -o "$stage/$archive"
(cd "$stage" && echo "$digest  $archive" | shasum -a 256 -c - && tar xf "$archive")
cp "$stage/$archive" "$licenses/"
cp "$stage/ffmpeg-$version/COPYING.LGPLv2.1" "$licenses/FFmpeg-LGPL-2.1.txt"
(
    cd "$stage/ffmpeg-$version"
    ./configure --disable-autodetect --disable-network --disable-doc --disable-debug \
        --disable-everything --disable-ffplay --disable-ffprobe --disable-x86asm \
        --enable-videotoolbox --enable-protocol=file,pipe,fd --enable-indev=lavfi \
        --enable-demuxer=rawvideo,matroska,wav,mov --enable-muxer=matroska,mp4,null,pcm_s16le,pcm_f32le \
        --enable-decoder=rawvideo,h264,mpeg4,aac,pcm_f32le,pcm_s16le,wrapped_avframe \
        --enable-encoder=h264_videotoolbox,mpeg4,aac,pcm_s16le,pcm_f32le,wrapped_avframe \
        --enable-parser=h264,mpeg4video,aac --enable-filter=color,format,scale,aresample,aformat,adelay,apad,amix,alimiter
    make -j"$(sysctl -n hw.logicalcpu)" ffmpeg
)
install -m 755 "$stage/ffmpeg-$version/ffmpeg" "$destination"
