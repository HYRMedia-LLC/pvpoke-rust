#!/usr/bin/env bash
# Tests of scripts/ci/parallel.sh.
set -euo pipefail
parallel="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/parallel.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/parallel-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
cd "${work}"

# expect <name> <exit code> <text in the output> <commands>
expect() {
  local out code=0
  out=$("${parallel}" <<<"$4" 2>&1) || code=$?
  if [[ ${code} != "$2" || ${out} != *"$3"* ]]; then
    printf 'FAIL %s: exit %s\n%s\n' "$1" "${code}" "${out}" >&2
    exit 1
  fi
  echo "ok   $1"
}

expect 'commands that pass' 0 'second' $'echo first\necho second'
expect 'the first command fails' 1 '::error::exit 3: exit 3' $'exit 3\necho last'
expect 'the last command fails' 1 '::error::exit 4: exit 4' $'echo first\nexit 4'
expect 'the output of a command that fails' 1 $'\nthe cause\n' 'echo the cause >&2; false'
expect 'a command that a signal stops' 1 '::error::exit 137' $'kill -9 $$\ntrue'
expect 'a part of a pipe fails' 1 '::error::exit 1' 'false | cat'
expect 'the first part of a list fails' 1 '::error::exit 1' 'false && echo last'
expect 'no commands' 2 'No commands' ''
if printf 'true\nfalse' | "${parallel}" >/dev/null; then
  echo 'FAIL a last line without a line end' >&2
  exit 1
fi
echo 'ok   a last line without a line end'
# Each command waits for the file of the other one, so they pass only at the same time.
cat >meet.sh <<'MEET'
touch "$1"
for _ in {1..100}; do
  if [[ -e $2 ]]; then exit; fi
  sleep 0.1
done
exit 1
MEET
expect 'the commands run at the same time' 0 '' $'bash meet.sh a b\nbash meet.sh b a'
