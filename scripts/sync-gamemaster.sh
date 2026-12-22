#!/usr/bin/env bash
# Copy the game master from master or from a specific commit on that branch.
set -euo pipefail
cd "$(dirname "$0")/.."
die() {
  echo "sync-gamemaster: $*" >&2
  exit 1
}

[[ $# -le 1 && ${1:-} =~ ^([0-9a-f]{40})?$ ]] || die "usage: $0 [full upstream commit SHA]"
old=$(jq -er '.commit' data/SOURCE.json)
[[ "${old}" =~ ^[0-9a-f]{40}$ ]] || die "invalid commit in data/SOURCE.json"
current=$(git hash-object data/gamemaster.json)
recorded=$(jq -er '.blob' data/SOURCE.json) || die "no blob in data/SOURCE.json"
[[ "${current}" == "${recorded}" ]] || die "local game master differs from data/SOURCE.json"

stage=$(mktemp -d data/.sync.XXXXXX)
trap 'rm -rf "$stage"' EXIT
# Fetch the commit history for ancestry checks. Read only the requested blob.
# Background maintenance would write to the clone while the trap deletes it.
repo=pvpoke/pvpoke
git clone --quiet --no-checkout --filter=tree:0 --single-branch --branch master --no-tags \
  -c maintenance.auto=false \
  "https://github.com/${repo}.git" "${stage}/upstream"
upstream=(git -C "${stage}/upstream")
head=$("${upstream[@]}" rev-parse HEAD)
sha=${1:-${head}}
"${upstream[@]}" merge-base --is-ancestor "${sha}" HEAD || die "commit is outside upstream master"
"${upstream[@]}" merge-base --is-ancestor "${old}" "${sha}" || die "refusing to move back or change history"
blob=$("${upstream[@]}" rev-parse "${sha}:src/data/gamemaster.json")
if [[ "${blob}" == "${current}" ]]; then
  echo "Game master unchanged at ${sha}"
  exit 0
fi

"${upstream[@]}" cat-file blob "${blob}" >"${stage}/gamemaster.json"
copied=$(git hash-object "${stage}/gamemaster.json")
[[ "${copied}" == "${blob}" ]] || die "upstream blob mismatch"
jq -e '.id == "gamemaster" and (.settings | type == "object") and
    ([.pokemon, .moves, .cups, .rankingScenarios] | all(type == "array" and length > 0))' \
  "${stage}/gamemaster.json" >/dev/null || die "invalid game master"
printf '{"repository":"%s","commit":"%s","blob":"%s"}\n' "${repo}" "${sha}" "${blob}" >"${stage}/SOURCE.json"
mv "${stage}/gamemaster.json" "${stage}/SOURCE.json" data/
echo "Updated game master from https://github.com/${repo}/compare/${old}...${sha}"
