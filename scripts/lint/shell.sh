#!/usr/bin/env bash
# Every shell script passes ShellCheck with all optional checks (.shellcheckrc) and has the shfmt format
# (.editorconfig). Exceptions are banned: no comment or setting turns off a check of ShellCheck or zizmor.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "${root}"

# git grep exits with 1 only if it finds nothing.
ban() {
  local code=0
  git grep --untracked -nE "$@" >&2 || code=$?
  [[ ${code} == 1 ]] || {
    echo 'Exceptions are banned. Fix the finding and delete the comment or setting.' >&2
    exit 1
  }
}
ban '#[[:space:]]*(shellcheck.*disable|zizmor: *ignore)' -- ':!*.md'
ban 'disable=' -- '*shellcheckrc'

# shfmt finds a script by its extension or its first line.
scripts() { git ls-files -z --cached --others --exclude-standard | xargs -0 shfmt --detect=all -f=0; }
scripts | xargs -0 shellcheck
scripts | xargs -0 shfmt -d
