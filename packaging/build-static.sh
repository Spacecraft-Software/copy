#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Build the programs of a release for one target, from the source archive.
#
#   packaging/build-static.sh <source archive> <Rust target> <name> [runner]
#
# Writes <name>.tar.gz next to the source archive. The programs are static, so
# they run on every Linux of that processor. The runner, such as `qemu-arm`,
# starts them on a machine with another processor.
set -eu

archive=$(realpath "$1")
target=$2
name=$3
runner=${4:-}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar xzf "$archive" -C "$work" --strip-components=1
cd "$work"

rustup toolchain install >&2
rustup target add "$target" >&2
# The linker of Rust needs no cross compiler, because no crate builds C code.
RUSTFLAGS="-C linker=rust-lld -C link-self-contained=yes --remap-path-prefix=$work=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
export RUSTFLAGS
# Without the symbol tables, which take a fifth of the file.
export CARGO_PROFILE_RELEASE_STRIP=symbols
CARGO_TARGET_DIR=$work/target cargo build --locked --release --target "$target" >&2
make info >&2

mkdir "$work/$name"
cp "target/$target/release/copy" "target/$target/release/move" \
    target/doc-manual/copy.info LICENSE LICENSES/MIT.txt "$work/$name"

# Use what was built: one copy that is checked, and one move.
cd "$work/$name"
$runner ./copy --version >&2
$runner ./copy --verify LICENSE a
$runner ./move a b
cmp LICENSE b
rm b
# The limit of CPY-SRS-062.
for program in copy move; do
    [ "$(stat -c %s "$program")" -le 5242880 ] || { echo "[ERROR] $program is over 5 MiB" >&2; exit 1; }
done

cd ..
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(stat -c %Y "$work/LICENSE")" \
    -cf "$name.tar" "$name"
gzip -9 -n "$name.tar"
mv "$name.tar.gz" "$(dirname "$archive")"
echo "$(dirname "$archive")/$name.tar.gz"
