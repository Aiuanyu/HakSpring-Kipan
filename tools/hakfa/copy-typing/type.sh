#!/bin/sh
# Types every plan over the real engine, each way of typing in a process of
# its own, a few at a time (JOBS, 2 unless set):
#   tools/hakfa/copy-typing/type.sh          each word with nothing learned
#   LEARN=1 tools/hakfa/copy-typing/type.sh  learning kept through an article
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=${COPY_TYPING_DIR:-$root/tools/hakfa/copy-typing/local}
out=$work/typed${LEARN:+-learned}
mkdir -p "$out"
cd "$root/desktop"
tester=$(cargo test --no-run --profile fuzz -p taigi-desktop-core --features user-data \
  --test typing_fuzz --message-format=json 2>/dev/null |
  sed -n 's/.*"name":"typing_fuzz".*"executable":"\([^"]*\)".*/\1/p' | tail -1)
[ -x "$tester" ] || { echo "the tester did not build" >&2; exit 1; }
export out tester
cd crates/taigi-desktop-core
for plan in "$work"/plan/*.tsv; do
  for way in word leader guided; do echo "$plan $way"; done
done | xargs -P "${JOBS:-2}" -n 2 sh -c '
  name=$(basename "$1" .tsv)
  KIPAN_COPY_PLAN=$1 KIPAN_COPY_OUT=$out/$name KIPAN_COPY_WAY=$2 KIPAN_COPY_LEARN=${LEARN:-} \
    "$tester" --nocapture copy_typing >"$out/$name.$2.log" 2>&1 ||
    { echo "$name $2 failed:"; grep -E "panicked|copy-typing" "$out/$name.$2.log"; }
' _
