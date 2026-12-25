#!/usr/bin/env bash
# Push a rebuilt dictionary and open its draft PR (.github/workflows/hakspring-watch.yml).
#
#   VERSION=<data version> COMMIT=<HakSpring commit> propose-dictionary.sh <dir>
#
# <dir> holds what the rebuild job made: dictionary.patch, rows.txt, coverage.txt.
# Safe to run again: pushing and opening the PR can fail apart from each other, so each
# is done only when it is still missing. Fails when no PR could be opened, with a link
# to open it by hand in the run's summary.
set -euo pipefail

out=$1
branch="chore/hakspring-$VERSION"
title="chore(dictionary): 客源翠資料換到 $VERSION"
summary=${GITHUB_STEP_SUMMARY:-/dev/stdout}

# Any state: a closed PR is a person's answer, not something to propose again.
existing=$(gh pr list --head "$branch" --state all --json url --jq '.[0].url // empty')
if [ -n "$existing" ]; then
  echo "$existing already proposes $VERSION: nothing to do" | tee -a "$summary"
  exit 0
fi

pushed_before=
if git ls-remote --exit-code origin "refs/heads/$branch" > /dev/null; then
  pushed_before=yes
else
  # 2 is "no such branch"; anything else is git not reaching the remote.
  status=$?
  [ "$status" -eq 2 ] || exit "$status"
  git switch -c "$branch"
  git apply --index "$out/dictionary.patch"
  git config user.name 'github-actions[bot]'
  git config user.email '41898282+github-actions[bot]@users.noreply.github.com'
  git commit -q -m "$title" -m "用客源翠 main 个 $COMMIT 重做詞庫，毋曾動著程式。"
  git push origin "$branch"
fi

{
  echo "客源翠个資料換版了，用 Aiuanyu/HakSpring@$COMMIT 重做企盤詞庫。這係自動開个草稿，愛人看過正合。"
  if [ -n "$pushed_before" ]; then
    echo
    echo "分支係頭擺就推好个，這擺無改著；下背个數字係這擺重做來算个，合以前請對分支再看一擺。"
  fi
  echo
  echo '詞條增減（加、減、檔案）摎覆蓋檢查：'
  echo
  echo '```'
  cat "$out/rows.txt"
  echo
  cat "$out/coverage.txt"
  echo '```'
  echo
  echo '- `association.bin` 無重做。'
  echo '- 機器人開个 PR 毋會自動跑 CI：對這隻 PR 撳 Close 再 Reopen 就會跑。'
  echo '- 規則摎檢查步驟：`docs/hakfa/new-words.md`。'
} > "$out/body.md"

if ! gh pr create --draft --base main --head "$branch" --title "$title" --body-file "$out/body.md"; then
  link="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/compare/main...$branch?expand=1"
  {
    echo "### 詞庫重做好了，PR 還吂開"
    echo
    echo "分支 \`$branch\` 在 GitHub 頂，毋過機器人開毋著 PR。請撳這裡開：$link"
    echo
    echo "PR 个說明做得用下背這段："
    echo
    cat "$out/body.md"
  } >> "$summary"
  echo "::error title=客源翠 $VERSION 个 PR 還吂開::$link"
  exit 1
fi
