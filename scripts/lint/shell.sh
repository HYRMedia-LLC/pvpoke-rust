#!/usr/bin/env bash
# Every shell script passes ShellCheck with all optional checks and has the shfmt format (.editorconfig).
# Exceptions are banned: no comment or setting turns off a check of ShellCheck, and no comment one of zizmor.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "${root}"

# git grep exits with 1 only if it finds nothing.
code=0
git grep --untracked -nE '#[[:space:]]*(shellcheck.*disable|zizmor: *ignore)' -- ':!*.md' >&2 || code=$?
if [[ ${code} != 1 ]]; then
  echo 'Exceptions are banned. Fix the finding and delete the comment.' >&2
  exit 1
fi

# shfmt finds a script by its extension or its first line. ShellCheck ignores .shellcheckrc and .editorconfig.
scripts() { git ls-files -z --cached --others --exclude-standard | xargs -0 shfmt --detect=all -f=0; }
scripts | xargs -0 shellcheck --norc --enable=all
scripts | xargs -0 shfmt -d
