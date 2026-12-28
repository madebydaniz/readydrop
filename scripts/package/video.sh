#!/usr/bin/env bash
# Build the two standalone GPL helpers. Use a fresh, space-free build root.
set -euo pipefail
cd "$1"
root=$PWD
jobs=${JOBS:-4}
prefix=$root/prefix
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
unset PKG_CONFIG_PATH
export CMAKE_POLICY_VERSION_MINIMUM=3.5
extra=()
suffix=
# Keep common flags in the arrays. macOS Bash 3 treats empty arrays as unset under -u.
vpx=(--disable-examples)
x264=(--enable-static)
target=(-DBUILD_SHARED_LIBS=OFF)
archiver=ar
case "$(uname -s)" in
  Darwin)
    export MACOSX_DEPLOYMENT_TARGET=14.0
    vpx+=(--target=arm64-darwin24-gcc)
    extra=(--enable-videotoolbox --enable-audiotoolbox --extra-libs=-lc++)
    ;;
  Linux)
    extra=(--extra-libs=-lstdc++)
    if [[ $(uname -m) == aarch64 ]]; then
      [[ ${2:-} != windows ]] || exit 1
      vpx+=(--target=arm64-linux-gcc)
    fi
    if [[ ${2:-} == windows ]]; then
      export CROSS=x86_64-w64-mingw32-
      archiver=${CROSS}ar
      suffix=.exe
      target+=(-DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64
              -DCMAKE_C_COMPILER=${CROSS}gcc -DCMAKE_CXX_COMPILER=${CROSS}g++
              -DCMAKE_RC_COMPILER=${CROSS}windres)
      x264+=(--host=x86_64-w64-mingw32 --cross-prefix="$CROSS")
      vpx+=(--target=x86_64-win64-gcc)
      extra+=(--enable-cross-compile --target-os=mingw32 --arch=x86_64 --cross-prefix="$CROSS"
              --pkg-config=pkg-config --extra-ldflags="-static -static-libgcc -static-libstdc++" --extra-libs=-lwinpthread)
    fi
    ;;
  *) echo "Unsupported build host" >&2; exit 1 ;;
esac
build() {
  local lib=$1 build=$2
  shift 2
  cmake -S "$root/src/$lib" -B "$root/$build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib "${target[@]}" "$@"
  cmake --build "$root/$build" -j "$jobs"
}
if [[ ! -e prefix/lib/libz.a ]]; then
  build zlib z
  cmake --install z
  if [[ -e prefix/lib/libzlibstatic.a ]]; then cp prefix/lib/libzlibstatic.a prefix/lib/libz.a; fi
  find prefix/lib -name 'libz.*' ! -name libz.a -delete
fi
if [[ ! -e prefix/lib/libopus.a ]]; then
  build opus opus-build -DOPUS_BUILD_PROGRAMS=OFF -DOPUS_BUILD_TESTING=OFF
  cmake --install opus-build
fi
if [[ ! -e prefix/lib/libx264.a ]]; then
  (cd src/x264 && ./configure --prefix="$prefix" "${x264[@]}" --disable-cli --disable-opencl &&
    make -j"$jobs" && make install)
fi
if [[ ! -e prefix/lib/libx265.a ]]; then
  flags=(-DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_LIBNUMA=OFF)
  if [[ $(uname) == Darwin ]]; then flags+=(-DENABLE_ASSEMBLY=OFF); fi
  build x265/source ten "${flags[@]}" -DHIGH_BIT_DEPTH=ON -DEXPORT_C_API=OFF
  build x265/source eight "${flags[@]}" -DLINKED_10BIT=ON
  cmake --install eight
  if [[ $(uname) == Darwin ]]; then
    /usr/bin/libtool -static -o "$prefix/lib/libx265.a" eight/libx265.a ten/libx265.a
  else
    printf 'CREATE %s/lib/libx265.a\nADDLIB eight/libx265.a\nADDLIB ten/libx265.a\nSAVE\nEND\n' "$prefix" | "$archiver" -M
  fi
fi
if [[ ! -e prefix/lib/libvpx.a ]]; then
  (cd src/vpx && ./configure --prefix="$prefix" "${vpx[@]}" --disable-tools \
    --disable-docs --disable-unit-tests --enable-vp9-highbitdepth && make -j"$jobs" && make install)
fi
if [[ ! -e prefix/lib/libaom.a ]]; then
  if [[ -n $suffix ]]; then target+=("-DCMAKE_TOOLCHAIN_FILE=$root/src/aom/build/cmake/toolchains/x86_64-mingw-gcc.cmake"); fi
  build aom aom-build -DENABLE_DOCS=OFF -DENABLE_TESTS=OFF -DENABLE_EXAMPLES=OFF -DENABLE_TOOLS=OFF
  cmake --install aom-build
fi
if [[ -n $suffix ]]; then
  # The implicit C++ libraries in x265.pc can force the shared GCC runtime.
  sed -i 's/-lgcc_s\b/-lgcc_eh/g' "$prefix/lib/pkgconfig/x265.pc"
fi
mkdir -p engine
cd engine
../src/ffmpeg/configure --prefix=/readydrop --disable-autodetect --enable-static --disable-shared \
  --disable-doc --disable-debug --disable-ffplay --disable-network --enable-gpl \
  --enable-libx264 --enable-libx265 --enable-libvpx --enable-libaom --enable-libopus --enable-zlib \
  --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib" "${extra[@]}"
make -j"$jobs" ffmpeg"$suffix" ffprobe"$suffix"
if [[ -n $suffix ]]; then
  "${CROSS}objdump" -p ffmpeg.exe ffprobe.exe | grep 'DLL Name' > dependencies.txt
  cat dependencies.txt
  if grep -Ei 'DLL Name: (lib|zlib|msys)' dependencies.txt; then exit 1; fi
fi
cp ffmpeg"$suffix" ffprobe"$suffix" "$root/video-runtime/"
