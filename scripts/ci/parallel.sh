#!/usr/bin/env bash
# Run each line of standard input as a command, all at the same time. Print the output of each command when it ends.
# Exit with 1 if a command fails. Two commands must not write the same file. Tests: scripts/ci/parallel_test.sh.
set -euo pipefail
logs=$(mktemp -d "${TMPDIR:-/tmp}/parallel.XXXXXX")
trap 'rm -rf "$logs"' EXIT

commands=()
pids=()
while IFS= read -r command || [[ -n ${command} ]]; do
  [[ -n ${command} ]] || continue
  log="${logs}/${#pids[@]}"
  (
    code=0
    bash -euo pipefail -c "${command}" >"${log}" 2>&1 </dev/null || code=$?
    echo "${SECONDS}" >"${log}.seconds"
    exit "${code}"
  ) &
  pids+=("$!")
  commands+=("${command}")
done
[[ ${#pids[@]} -gt 0 ]] || {
  echo 'No commands on standard input.' >&2
  exit 2
}

failed=0
for i in "${!pids[@]}"; do
  code=0
  wait "${pids[i]}" || code=$?
  seconds=$(cat "${logs}/${i}.seconds")
  echo "::group::${commands[i]} (exit ${code}, ${seconds} s)"
  cat "${logs}/${i}"
  echo '::endgroup::'
  if [[ ${code} != 0 ]]; then
    echo "::error::exit ${code}: ${commands[i]}"
    failed=1
  fi
done
exit "${failed}"
