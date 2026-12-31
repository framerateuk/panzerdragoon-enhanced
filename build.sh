#!/bin/sh
# Builds dist/PanzerDragoonEnhanced.exe, and dist/ddraw.dll that is in it (Windows, Git Bash; Rust with the targets i686- and x86_64-pc-windows-msvc).
# build.sh dll: only the DLL.
cd "$(dirname "$0")" || exit 1
export PATH="$HOME/.cargo/bin:$PATH" MSYS2_ENV_CONV_EXCL=RUSTFLAGS
export RUSTFLAGS="-Ctarget-feature=+crt-static --remap-path-prefix=$(cygpath -w ~)= --remap-path-prefix=$(cygpath -w ~/.rustup)= --remap-path-prefix=$(cygpath -w ~/.cargo/registry/src)= --remap-path-prefix=$(cygpath -w "$PWD")="
cargo build --release -p ddraw --target i686-pc-windows-msvc || exit 1
mkdir -p dist && cp target/i686-pc-windows-msvc/release/ddraw.dll dist/
[ "$1" = dll ] && exit
# (the CRT filters: see README; without them the program works, its CRT tab says that they are missing)
mkdir -p work; [ -f work/crt-shaders.pak ] || { echo "no work/crt-shaders.pak: no CRT filters"; : > work/crt-shaders.pak; }
export PANZER_DLL="$(cygpath -m "$PWD/dist/ddraw.dll")" PANZER_PAK="$(cygpath -m "$PWD/work/crt-shaders.pak")"
[ "$1" = test ] && { cargo test --release -p panzer-disc -p PanzerDragoonEnhanced --target x86_64-pc-windows-msvc; exit; }
cargo build --release -p PanzerDragoonEnhanced --target x86_64-pc-windows-msvc || exit 1
cp target/x86_64-pc-windows-msvc/release/PanzerDragoonEnhanced.exe dist/
