#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Write the source archive of a release and print its path.
#
#   packaging/source-archive.sh [directory] [commit]
#
# The archive depends only on the committed files, without `packaging/`. The
# checksum is therefore known before the tag exists, and the package definitions,
# which hold it, cannot be in the archive. The time stamp is the
# release date in CHANGELOG.md.
set -eu

out=${1:-target/release-files}
commit=${2:-HEAD}
version=$(git show "$commit:Cargo.toml" | sed -n 's/^version = "\(.*\)"$/\1/p')
date=$(git show "$commit:CHANGELOG.md" |
    sed -n "s/^## $version - \([0-9]\{4\}-[0-9][0-9]-[0-9][0-9]\)\$/\1/p")
if [ -z "$date" ]; then
    echo "[ERROR] CHANGELOG.md has no line \`## $version - YYYY-MM-DD\`" >&2
    exit 1
fi

mkdir -p "$out"
file=$out/copy-$version.tar
# A tree, not a commit: `git archive` would write the commit id into the file.
git -c tar.umask=0022 archive --format=tar --prefix="copy-$version/" \
    --mtime="$date 00:00:00 +0000" -o "$file" "$commit^{tree}" -- . ":(exclude)packaging"
gzip -9 -n -f "$file"
echo "$file.gz"
