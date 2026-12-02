#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
ndk=${ANDROID_NDK_HOME:-"$ANDROID_HOME/ndk/28.2.13676358"}
host=$(uname -s | tr '[:upper:]' '[:lower:]')
tools="$ndk/toolchains/llvm/prebuilt/$host-x86_64/bin"
# Android provides pthread in libc. unrar_sys requests the Unix library name.
mkdir -p build/ndk-link
printf 'INPUT(-lc)\n' > build/ndk-link/libpthread.so
for pair in 'aarch64-linux-android arm64-v8a' 'x86_64-linux-android x86_64'; do
    read -r target abi <<< "$pair"
    var=${target^^}
    env "CC_${target//-/_}=$tools/${target}26-clang" "CXX_${target//-/_}=$tools/${target}26-clang++" "AR_${target//-/_}=$tools/llvm-ar" \
      "CARGO_TARGET_${var//-/_}_RUSTFLAGS=-Lnative=$PWD/build/ndk-link -Clink-arg=-lc++_static -Clink-arg=-lc++abi" \
      "CARGO_TARGET_${var//-/_}_LINKER=$tools/${target}26-clang" \
      cargo build --locked --release --manifest-path native/Cargo.toml --target-dir build/native --target "$target"
    mkdir -p "app/build/native-libs/$abi"
    cp "build/native/$target/release/librustreader_android.so" "app/build/native-libs/$abi/"
done
