#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Check that the package definitions and the manifest match the commit.
#
#   packaging/check.sh [tag]
#
# Run it before a release. The release job runs it again, with the tag.
set -eu
cd "$(dirname "$0")/.."

fail() {
    echo "[ERROR] $1" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
[ "${1:-copy-v$version}" = "copy-v$version" ] || fail "tag $1 is not copy-v$version"

archive=$(packaging/source-archive.sh)
hex=$(sha256sum "$archive" | cut -d' ' -f1)
# Guix writes the same checksum in the alphabet of Nix.
base32=$(python3 - "$hex" <<'PYTHON'
import sys

number = int.from_bytes(bytes.fromhex(sys.argv[1]), "little")
alphabet = "0123456789abcdfghijklmnpqrsvwxyz"
print("".join(alphabet[number >> 5 * i & 31] for i in reversed(range(52))))
PYTHON
)

has() {
    grep -qF -- "$2" "packaging/$1" || fail "packaging/$1 does not have: $2"
}
has PKGBUILD "pkgver=$version"
has PKGBUILD "sha256sums=('$hex')"
has .SRCINFO "pkgver = $version"
has .SRCINFO "sha256sums = $hex"
has default.nix "version = \"$version\";"
has default.nix "sha256 = \"$hex\";"
has guix.scm "(version \"$version\")"
has guix.scm "(base32 \"$base32\")"
has MANIFEST.md "copy-v$version"
has MANIFEST.md "$hex"

# The crates of the Guix package are those of Cargo.lock.
sed -n '/^name = /{N;s/name = "\(.*\)"\nversion = "\(.*\)"/\1 \2/p;}' Cargo.lock |
    grep -v "^copy $version\$" | sort >target/lock.txt
sed -n 's/^ *(crate-source "\([^"]*\)" "\([^"]*\)".*/\1 \2/p' packaging/guix.scm |
    sort >target/guix.txt
diff target/lock.txt target/guix.txt >&2 || fail "packaging/guix.scm and Cargo.lock differ"

echo "[OK] the packages match $archive"
echo "sha256 $hex"
echo "base32 $base32"
