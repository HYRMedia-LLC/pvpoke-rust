#!/usr/bin/env bash
# No god types: a Rust type has at most 25 methods of its own (`impl X`, not `impl Trait for X`), counted over all
# files. Clippy has no such lint. clippy.toml has the limits of a function. Tests: scripts/lint/methods_test.sh.
set -euo pipefail
awk_program="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/god-types.awk"
root=$(git rev-parse --show-toplevel)
cd "${root}"

list=$(git -c core.quotePath=false ls-files --cached --others --exclude-standard '*.rs')
files=()
while IFS= read -r file; do
  [[ -f ${file} ]] && files+=("${file}")
done <<<"${list}"

found=$(awk -v max=25 -f "${awk_program}" "${files[@]}" | sort)
if [[ -n ${found} ]]; then
  echo 'Give a job of a type with too many methods its own type or free functions:' >&2
  echo "${found}" >&2
  exit 1
fi
