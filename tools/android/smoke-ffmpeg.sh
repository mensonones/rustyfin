#!/usr/bin/env bash
# Teste real dos binários extraídos do APK em um aparelho Android arm64 com adb.
set -euo pipefail
[[ $# == 1 ]] || { echo "Uso: $0 <APK Android>" >&2; exit 2; }
apk="$(realpath "$1")"
tmp="$(mktemp -d)"
remoto="$(adb shell mktemp -d /data/local/tmp/rustyfin-ffmpeg.XXXXXX | tr -d '\r')"
[[ "$remoto" == /data/local/tmp/rustyfin-ffmpeg.* ]] || exit 1
trap 'rm -rf -- "$tmp"; adb shell rm -rf "$remoto" >/dev/null 2>&1 || true' EXIT
for prog in ffmpeg ffprobe; do
    unzip -p "$apk" "lib/arm64-v8a/lib$prog.so" > "$tmp/$prog"
    adb push "$tmp/$prog" "$remoto/$prog" >/dev/null
    adb shell chmod 755 "$remoto/$prog"
done
adb shell "$remoto/ffmpeg -hide_banner -version"
adb shell "$remoto/ffmpeg -nostdin -hide_banner -loglevel error \
    -f lavfi -i color=size=160x90:rate=25 -f lavfi -i sine=frequency=440 \
    -t 1 -c:v libx264 -pix_fmt yuv420p -c:a aac -f hls -hls_time 1 \
    -hls_list_size 0 $remoto/test.m3u8"
codecs="$(adb shell "$remoto/ffprobe -v error -show_entries stream=codec_name \
    -of csv=p=0 $remoto/test.m3u8" | tr -d '\r')"
grep -qx h264 <<< "$codecs"
grep -qx aac <<< "$codecs"
echo "OK: FFmpeg e ffprobe do APK geram e leem HLS H.264 + AAC."
