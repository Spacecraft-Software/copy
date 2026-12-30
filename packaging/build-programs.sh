#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Build the programs of a release for one target, from the source archive.
#
#   packaging/build-programs.sh <source archive> <Rust target> <name> [runner]
#
# Writes <name>.tar.gz next to the source archive. Programs for Linux are static,
# so they run on every Linux of that processor. The runner, such as `qemu-arm`,
# starts them on a machine with another processor; `none` does not start them,
# and then packaging/try-programs.sh has to do that elsewhere.
#
# MANUAL can name a finished copy.info, for a machine without Texinfo.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
target=$2
name=$3
runner=${4:-}
manual=${MANUAL:+$(realpath "$MANUAL")}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar xzf "$archive" -C "$work" --strip-components=1
cd "$work"

rustup toolchain install >&2
rustup target add "$target" >&2
case $target in
    # The linker of Rust needs no cross compiler, because no crate builds C code.
    *-linux-musl*) flags="-C linker=rust-lld -C link-self-contained=yes" ;;
    *) flags= ;;
esac
RUSTFLAGS="$flags --remap-path-prefix=$work=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
export RUSTFLAGS
# Without the symbol tables, which take a fifth of the file.
export CARGO_PROFILE_RELEASE_STRIP=symbols
CARGO_TARGET_DIR=$work/target cargo build --locked --release --target "$target" >&2
[ -n "$manual" ] || { make info >&2; manual=target/doc-manual/copy.info; }

mkdir "$work/$name"
cp "target/$target/release/copy" "target/$target/release/move" \
    "$manual" LICENSE LICENSES/MIT.txt "$work/$name"

cd "$work/$name"
# An ARM Mac refuses a program without a valid signature. This one, `-`, names
# nobody and needs no key.
case $target in *-apple-*)
    codesign --force --sign - copy move
    codesign --verify --strict copy move
    ;;
esac
[ "$runner" = none ] || "$here/try-programs.sh" . "$runner"
# The limit of CPY-SRS-062.
for program in copy move; do
    [ "$(wc -c < "$program")" -le 5242880 ] || { echo "[ERROR] $program is over 5 MiB" >&2; exit 1; }
done

cd ..
# macOS has GNU tar under another name, if at all.
tar=$(command -v gtar || command -v tar)
"$tar" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(date -r "$work/LICENSE" +%s)" \
    -cf "$name.tar" "$name"
gzip -9 -n "$name.tar"
mv "$name.tar.gz" "$(dirname "$archive")"
echo "$(dirname "$archive")/$name.tar.gz"
