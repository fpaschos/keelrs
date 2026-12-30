#!/usr/bin/env bash
# Test .githooks/pre-commit on a small repo in a temporary folder, with a
# scripts/checks.sh that refuses a code.txt with the word BAD, or a helper.txt
# that code.txt needs and that is missing. scripts/checks.sh runs this test.
#   usage: .githooks/test-pre-commit.sh

set -uo pipefail
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_{AUTHOR,COMMITTER}_NAME=Test GIT_{AUTHOR,COMMITTER}_EMAIL=test@example.com

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tmp=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/t"
export TMPDIR=$tmp/t RUNS=$tmp/runs
bad=0

fresh() { # a new repo with one commit, and a git worktree of it
  rm -rf "$tmp/repo" "$tmp/tree" "$tmp/other"
  mkdir -p "$tmp/repo/scripts" "$tmp/repo/.githooks"
  cd "$tmp/repo" || exit 1
  cp "$here/pre-commit" .githooks/
  cat >scripts/checks.sh <<'CHECKS'
#!/usr/bin/env bash
cd "$(dirname "$0")/.." || exit 1
echo run >>"$RUNS"
git diff --quiet HEAD -- code.txt && exit 0 # --if-changed
grep -n BAD code.txt && exit 1
grep -q STOP code.txt && kill -9 $PPID # a run that is stopped
! grep -q helper code.txt || [[ -f helper.txt ]] || { echo "no helper.txt"; exit 1; }
CHECKS
  chmod +x scripts/checks.sh
  echo good >code.txt; echo doc >doc.txt
  mkdir examples; echo x >examples/x.txt; echo target >.gitignore
  git init -q -b main && git add -A && git commit -qm start &&
    git config core.hooksPath .githooks && git worktree add -q "$tmp/tree" -b tree || exit 1
  trees=2
}

# expect <passes|refused> <name> <git commit arguments...>: commit, and see that
# the checks ran one time and that the user's files and index stay.
expect() {
  local want=$1 name=$2 got=passes before out; shift 2
  before=$(git diff; git ls-files --others)
  : >"$RUNS"
  out=$(git commit -m x "$@" 2>&1) || got=refused
  [[ $got == "$want" ]] || { echo "FAIL $name: $got, not $want: $out"; bad=1; }
  [[ $got == passes || $out == *BAD* || $out == *helper* ]] || { echo "FAIL $name: no reason shown: $out"; bad=1; }
  [[ $(wc -l <"$RUNS") -eq 1 ]] || { echo "FAIL $name: the checks ran $(wc -l <"$RUNS") times"; bad=1; }
  [[ $# -gt 0 || $(git diff; git ls-files --others) == "$before" ]] || { echo "FAIL $name: unstaged work changed"; bad=1; }
  [[ -z $(ls -A "$TMPDIR") && $(git worktree list | wc -l) -eq $trees ]] || { echo "FAIL $name: a temporary checkout stays, or another git worktree is lost"; bad=1; }
}

for place in repo tree; do
  at() { fresh; cd "$tmp/$place" || exit 1; }
  at; echo BAD >code.txt; git add .
  expect refused "$place: staged fault"
  at; echo better >code.txt; git add .
  expect passes "$place: correct change"
  at; echo BAD >code.txt; git add .; echo good >code.txt
  expect refused "$place: staged fault, fixed only on disk"
  at; echo BAD >new.txt; mv new.txt code.txt; git add .; rm code.txt
  expect refused "$place: staged fault, file deleted only on disk"
  at; echo better >code.txt; git add .; echo BAD >code.txt
  expect passes "$place: correct staged change, unstaged fault"
  at; echo more >doc.txt; git add .; echo BAD >code.txt
  expect passes "$place: document staged, unstaged fault"
  at; echo helper >code.txt; git add .; echo x >helper.txt
  expect refused "$place: staged file needs an untracked file"
  at; echo BAD >code.txt; git add .; echo more >doc.txt
  expect passes "$place: commit of one path" doc.txt
  expect refused "$place: commit of the other path" code.txt
  at; git worktree add -q --detach "$tmp/other"; trees=3
  echo staged >"$tmp/other/new.txt"; git -C "$tmp/other" add new.txt; mv "$tmp/other" "$tmp/away"
  echo better >code.txt; git add .; echo more >doc.txt
  expect passes "$place: another git worktree is away"
  mv "$tmp/away" "$tmp/other"; out=$(git -C "$tmp/other" status --short 2>&1)
  [[ $out == "A  new.txt" ]] || { echo "FAIL $place: the git worktree that was away lost its staged change: $out"; bad=1; }
  at; echo STOP >code.txt; git add .; echo more >doc.txt
  git commit -qm x 2>/dev/null; rm -rf "$TMPDIR"/*
  echo better >code.txt; git add code.txt
  expect passes "$place: after a stopped run whose temporary folder is gone"
done

((bad)) || echo "test-pre-commit.sh: ok"
exit $bad
