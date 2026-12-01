#!/usr/bin/env bash
# Brings the checker, the test cases and the rules up to date with the Mini-SVM template.
#
#   bash scripts/update-starter.sh
#
# Your work is never touched: crates/engine, SPEC.md, DIVERGENCE.md and TIMELOG.md stay exactly
# as they are. Everything else the template owns (the harness, the record types, the corpus, the
# scripts, CI, the agent's rules) is replaced by the template's current version, and the result
# is committed as one commit you can read before you push.
#
# A repository made from a GitHub template never receives the template's later changes on its
# own. When your teacher announces an update (new test cases, a fix to the checker), run this.
set -euo pipefail

template="${MINI_SVM_TEMPLATE:-https://github.com/3uild-3thos/turbin3-mini-svm.git}"
cd "$(git rev-parse --show-toplevel)"

if [ -n "$(git status --porcelain)" ]; then
  echo "Commit or stash your changes first: this makes one commit of its own." >&2
  exit 1
fi

echo "== fetching the template"
git fetch --quiet "$template" main
incoming=$(git rev-parse --short FETCH_HEAD)

# What the template owns. Anything not listed here is yours.
owned=(crates/harness crates/record corpus scripts .github .claude/locked .claude/settings.json
  CLAUDE.md README.md Cargo.toml Cargo.lock rust-toolchain.toml .gitignore)

# Files the template deleted go too, but only inside what it owns.
for path in "${owned[@]}"; do
  git ls-files -- "$path" | while IFS= read -r file; do
    git cat-file -e "FETCH_HEAD:$file" 2>/dev/null || git rm --quiet -- "$file"
  done
done
for path in "${owned[@]}"; do
  if git cat-file -e "FETCH_HEAD:$path" 2>/dev/null; then
    git checkout FETCH_HEAD -- "$path"
  fi
done

# The template's Cargo.lock doesn't know the crates you added to your engine. Let cargo add them
# back without upgrading anything else.
cargo metadata --format-version 1 >/dev/null
git add -A -- "${owned[@]}"

if git diff --cached --quiet; then
  echo "Already up to date with the template ($incoming)."
  exit 0
fi

echo "== what changed"
git diff --cached --stat | tail -n 20
git commit --quiet -m "Update the starter from the template at $incoming"
echo
echo "Committed. Check it still builds and see your new score, then push:"
echo "  cargo test --workspace && cargo run -p svm-lab-harness -- corpus/dev.jsonl"
echo "  git push"
