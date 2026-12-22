#!/usr/bin/env bash
# No exceptions to a lint: no allow or expect attribute, no formatter skip and no allow level in Cargo.toml.
# Fix the finding. Tests: scripts/lint/exceptions_test.sh.
set -euo pipefail
perl_program="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lint-attributes.pl"
root=$(git rev-parse --show-toplevel)
cd "${root}"

# list_files <pathspec>: puts the paths of the files in `files`.
files=()
list_files() {
  local list file
  list=$(git -c core.quotePath=false ls-files --cached --others --exclude-standard "$1")
  files=()
  while IFS= read -r file; do
    if [[ -f ${file} ]]; then files+=("${file}"); fi
  done <<<"${list}"
}

list_files '*.rs'
found=$(perl "${perl_program}" ${files[@]+"${files[@]}"})
list_files '*Cargo.toml'
found+=$(awk '/=[[:space:]]*["\047]allow["\047]/ { print "\n" FILENAME ":" FNR ": an allow level" }' /dev/null ${files[@]+"${files[@]}"})
if [[ -n ${found} ]]; then
  echo 'An exception to a lint. Fix the finding and delete the exception:' >&2
  echo "${found}" >&2
  exit 1
fi
