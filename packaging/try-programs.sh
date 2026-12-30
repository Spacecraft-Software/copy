#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Use the programs in a directory: ask, one copy that is checked, and one move.
#
#   packaging/try-programs.sh <directory> [runner]
set -eu

programs=$(cd "$1" && pwd)
runner=${2:-}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
echo new > source
echo old > kept

$runner "$programs/copy" --version
$runner "$programs/copy" --verify source a
$runner "$programs/move" a b
cmp source b
status=0
$runner "$programs/copy" source kept < /dev/null || status=$?
[ "$status" = 2 ] && [ "$(cat kept)" = old ] || { echo "[ERROR] a file was replaced without a question" >&2; exit 1; }
