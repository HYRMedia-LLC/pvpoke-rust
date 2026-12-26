#!/usr/bin/env bash
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "${root}"
blob=$(jq -er '.blob' data/SOURCE.json)
current=$(git hash-object data/gamemaster.json)
if [[ "${current}" != "${blob}" ]]; then
  echo 'The game master does not match the upstream blob in data/SOURCE.json.' >&2
  exit 1
fi
counts=$(jq -er '"Loaded \(.pokemon | length) species and \(.moves | length) moves"' data/gamemaster.json)
if [[ ${1:-} == --doctor ]]; then
  cargo metadata --offline --locked --no-deps --format-version 1 |
    jq -e '.packages[] | select(.name == "pvpoke-rust") | .targets[] | select(.name == "battle" and .kind == ["example"]) | .src_path'
  echo "${blob} ${counts}"
  exit 0
fi
[[ $# == 0 ]] || {
  echo "Usage: $0 [--doctor]" >&2
  exit 2
}

git_dir=$(git rev-parse --absolute-git-dir)
proof=$(mktemp -d "${git_dir}/verify.XXXXXX")
echo "Evidence: ${proof}"
mkdir "${proof}/run"
trap 'rm -rf "$proof/target"; rmdir "$proof/run" 2>/dev/null || true' EXIT
# CI sets CARGO_TARGET_DIR to reuse the compiled dependencies. Without it, each run compiles in a new directory.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${proof}/target}"
[[ ${CARGO_TARGET_DIR} == /* ]] || CARGO_TARGET_DIR="${root}/${CARGO_TARGET_DIR}"
cp data/SOURCE.json "${proof}/"

(
  set -x
  cargo test --locked --color never
) 2>&1 | tee "${proof}/tests"
grep -Fxq 'test battle::dp_queue::tests::bounded_queue_order ... ok' "${proof}/tests" || {
  echo 'The queue order test did not run. Check the test name and filters.' >&2
  exit 1
}

(
  set -x
  cargo build --locked --example battle
) 2>&1 | tee "${proof}/build.log"
code=0
(cd "${proof}/run" && set -x && "${CARGO_TARGET_DIR}/debug/examples/battle") >"${proof}/stdout" 2>"${proof}/trace" || code=$?
echo "${code}" >"${proof}/exit"
ls -A "${proof}/run" >"${proof}/files"
cat "${proof}/stdout"
if [[ "${code}" -ne 0 ]] || [[ -s "${proof}/files" ]]; then
  cat "${proof}/trace" "${proof}/files" >&2
  echo "Expected exit 0 and no files in ${proof}/run. Got exit ${code}." >&2
  exit 1
fi
diff -u - "${proof}/stdout" <<EXPECTED
${counts}
Charizard won with 89 HP
closers #1 Charizard (591)
closers #2 Venusaur (408)
EXPECTED
