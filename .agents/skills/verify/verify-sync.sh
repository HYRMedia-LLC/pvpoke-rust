#!/usr/bin/env bash
# Exercise the real sync command in a disposable copy with two upstream revisions.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "${root}"
git_dir=$(git rev-parse --absolute-git-dir)
proof=$(mktemp -d "${git_dir}/verify-sync.XXXXXX")
echo "Evidence: ${proof}"
work="${proof}/work"
mkdir -p "${work}/scripts" "${work}/data"
trap 'echo "$?" > "$proof/exit"; rm -rf "$work"' EXIT
cp scripts/sync-gamemaster.sh "${work}/scripts/"
sha=$(jq -er .commit data/SOURCE.json)
old=a977965d47354ab67c060e4c5941a56e5d13c4f6
(
  set -x
  git clone --quiet --no-checkout --filter=tree:0 --single-branch --branch master --no-tags \
    -c maintenance.auto=false \
    https://github.com/pvpoke/pvpoke.git "${work}/upstream"
  restore_snapshot() {
    git -C "${work}/upstream" show "${old}:src/data/gamemaster.json" >"${work}/data/gamemaster.json"
    cp "${proof}/before.json" "${work}/data/SOURCE.json"
  }
  blob=$(git -C "${work}/upstream" rev-parse "${old}:src/data/gamemaster.json")
  jq --arg commit "${old}" --arg blob "${blob}" '.commit=$commit | .blob=$blob' data/SOURCE.json >"${proof}/before.json"
  restore_snapshot
  "${work}/scripts/sync-gamemaster.sh" "${sha}"
  cmp data/gamemaster.json "${work}/data/gamemaster.json"
  cmp data/SOURCE.json "${work}/data/SOURCE.json"
  cp "${work}/data/SOURCE.json" "${proof}/after.json"
  "${work}/scripts/sync-gamemaster.sh" "${sha}"
  cmp data/gamemaster.json "${work}/data/gamemaster.json"
  cmp data/SOURCE.json "${work}/data/SOURCE.json"
  if "${work}/scripts/sync-gamemaster.sh" "${old}" 2>"${proof}/rollback"; then exit 1; fi
  grep -Fq 'refusing to move back' "${proof}/rollback"
  cmp data/gamemaster.json "${work}/data/gamemaster.json"
  cmp data/SOURCE.json "${work}/data/SOURCE.json"
  restore_snapshot
  "${work}/scripts/sync-gamemaster.sh"
  cp "${work}/data/SOURCE.json" "${proof}/master.json"
  expected=$(git -C "${work}/upstream" rev-parse HEAD:src/data/gamemaster.json)
  got=$(git hash-object "${work}/data/gamemaster.json")
  test "${got}" = "${expected}"
  got=$(jq -er .blob "${proof}/master.json")
  test "${got}" = "${expected}"
  expected=$(git -C "${work}/upstream" rev-parse HEAD)
  got=$(jq -er .commit "${proof}/master.json")
  test "${got}" = "${expected}"
) 2>&1 | tee "${proof}/trace"
