#!/usr/bin/env bash
# Every shell script passes ShellCheck with all optional checks (.shellcheckrc) and has the shfmt format
# (.editorconfig). Exceptions are banned: no comment turns off a check of ShellCheck or zizmor.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "${root}"

ignored='#[[:space:]]*(shellcheck.*disable|zizmor: *ignore)|^disable='
if git grep --untracked -nE "${ignored}" -- ':!*.md' >&2; then
  echo 'Exceptions are banned. Fix the finding and delete the comment.' >&2
  exit 1
fi

# shfmt finds a script by its extension or its first line.
scripts=$(git ls-files -z --cached --others --exclude-standard | xargs -0 shfmt -f)
tr '\n' '\0' <<<"${scripts}" | xargs -0 shellcheck
tr '\n' '\0' <<<"${scripts}" | xargs -0 shfmt -d
