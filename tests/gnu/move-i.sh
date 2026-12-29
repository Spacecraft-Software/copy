# Ensure `move -i` without a terminal refuses and changes nothing. Prompts on a
# terminal are tested in tests/overwrite.rs.
#
# Independent reimplementation in the spirit of the GNU coreutils mv tests.
# Requires a `move` binary on PATH.

set -eu
COPY_TEST_ASK=1
export COPY_TEST_ASK

fail=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

echo new > a.txt
echo old > b.txt

rc=0
printf 'y\n' | move -i a.txt b.txt 2>/dev/null || rc=$?
test "$rc" -eq 2 || { echo "ERROR: expected exit code 2, got $rc"; fail=1; }

test "$(cat b.txt)" = old || { echo "ERROR: a refused move overwrote the destination"; fail=1; }
test -e a.txt || { echo "ERROR: a refused move removed the source"; fail=1; }

exit $fail
