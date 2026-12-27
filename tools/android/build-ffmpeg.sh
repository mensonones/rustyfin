#!/usr/bin/env bash
# Compila os executáveis PIE do FFmpeg para Android arm64, com x264 estático.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Uso: $0 <diretório do NDK> <diretório de saída>" >&2
    exit 2
fi
ndk="$(realpath "$1")"
mkdir -p "$2"
saida="$(realpath "$2")"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
toolchain="$ndk/toolchains/llvm/prebuilt/linux-x86_64"
bin="$toolchain/bin"
cc="$bin/aarch64-linux-android28-clang"
[[ -x "$cc" ]] || { echo "NDK Linux x86_64 incompatível: $ndk" >&2; exit 1; }

# Commits completos, não branches mutáveis. FFmpeg n9.0 e x264 stable.
ffmpeg_sha=d32b387f2b0a484599d4587d651891f0c63c4238
x264_sha=31e19f92f00c7003fa115047ce50978bc98c3a0d

tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
prefix="$tmp/prefix"
jobs="${JOBS:-$(nproc)}"

baixar() {
    local repositorio="$1" revisao="$2" destino="$3"
    git init --quiet "$destino"
    git -C "$destino" remote add origin "$repositorio"
    git -C "$destino" fetch --quiet --depth=1 origin "$revisao"
    git -C "$destino" checkout --quiet --detach FETCH_HEAD
    [[ "$(git -C "$destino" rev-parse HEAD)" == "$revisao" ]]
}
baixar https://github.com/FFmpeg/FFmpeg.git "$ffmpeg_sha" "$tmp/ffmpeg"
baixar https://github.com/mirror/x264.git "$x264_sha" "$tmp/x264"

# Não deixa o pkg-config usar bibliotecas do host.
export PKG_CONFIG_PATH=""
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR=""
export LC_ALL=C
export SOURCE_DATE_EPOCH="$(git -C "$tmp/ffmpeg" show -s --format=%ct HEAD)"

# Monta o código-fonte correspondente, incluindo os scripts de compilação/verificação.
# As licenças originais (COPYING/LICENSE) são preservadas pelos git archives.
fontes="$tmp/fontes"
mkdir -p "$fontes"
git -C "$tmp/ffmpeg" archive --prefix=ffmpeg/ HEAD | tar -xf - -C "$fontes"
git -C "$tmp/x264" archive --prefix=x264/ HEAD | tar -xf - -C "$fontes"
cp "$script_dir/build-ffmpeg.sh" "$script_dir/verify_ffmpeg.py" "$fontes/"
printf 'FFmpeg=%s\nx264=%s\nNDK=%s\nABI=arm64-v8a\nAPI=28\n' \
    "$ffmpeg_sha" "$x264_sha" "$(cat "$ndk/source.properties")" > "$fontes/BUILD-INFO.txt"

(
    cd "$tmp/x264"
    CC="$cc" AR="$bin/llvm-ar" RANLIB="$bin/llvm-ranlib" \
        STRIP="$bin/llvm-strip" STRINGS="$bin/llvm-strings" PKGCONFIG=pkg-config \
        ./configure --host=aarch64-linux-android --cross-prefix="$bin/llvm-" \
            --sysroot="$toolchain/sysroot" --prefix="$prefix" \
            --enable-static --enable-pic --disable-cli --disable-opencl \
            --disable-avs --disable-swscale --disable-lavf --disable-ffms \
            --disable-gpac --disable-lsmash
    make -j"$jobs"
    make install
)

(
    cd "$tmp/ffmpeg"
    ./configure \
        --prefix="$prefix" --arch=aarch64 --target-os=android --enable-cross-compile \
        --sysroot="$toolchain/sysroot" --cc="$cc" \
        --cxx="$bin/aarch64-linux-android28-clang++" --as="$cc" \
        --ar="$bin/llvm-ar" --nm="$bin/llvm-nm" --ranlib="$bin/llvm-ranlib" \
        --strip="$bin/llvm-strip" --pkg-config=pkg-config --pkg-config-flags=--static \
        --disable-autodetect --enable-static --disable-shared --enable-pic \
        --enable-gpl --disable-nonfree --enable-libx264 \
        --enable-jni --enable-mediacodec --enable-zlib \
        --disable-ffplay --disable-doc --disable-debug --enable-small \
        --extra-cflags="-I$prefix/include -fPIE" \
        --extra-ldflags="-L$prefix/lib -pie -Wl,-z,max-page-size=16384,-z,common-page-size=16384"

    # O configure pode desabilitar componentes com dependências não encontradas.
    # Falha a release antes de empacotar se estiver sem qualquer requisito do HLS.
    for componente in LIBX264_ENCODER H264_MEDIACODEC_ENCODER AAC_ENCODER HLS_MUXER LAVFI_INDEV; do
        grep -Eq "^#define CONFIG_${componente} 1$" config_components.h || {
            echo "Componente obrigatório ausente: $componente" >&2
            exit 1
        }
    done
    make -j"$jobs" ffmpeg ffprobe
    for prog in ffmpeg ffprobe; do
        "$bin/llvm-strip" --strip-unneeded "$prog"
        install -m 0755 "$prog" "$saida/lib$prog.so"
    done
    cp config.h config_components.h "$fontes/"
)

python3 "$script_dir/verify_ffmpeg.py" "$bin/llvm-readelf" \
    "$saida/libffmpeg.so" "$saida/libffprobe.so"
(
    cd "$saida"
    sha256sum libffmpeg.so libffprobe.so > ffmpeg-binaries.sha256
)
cp "$saida/ffmpeg-binaries.sha256" "$fontes/"
tar -C "$fontes" -czf "$saida/ffmpeg-sources.tar.gz" .
(
    cd "$saida"
    sha256sum ffmpeg-sources.tar.gz > ffmpeg-sources.tar.gz.sha256
)
