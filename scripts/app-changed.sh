#!/usr/bin/env bash
# Prints "true" if the app needs building for the changes between two
# commits, "false" if only the website, docs or READMEs changed.
# Used by .github/workflows/build.yml; run it locally the same way:
#   scripts/app-changed.sh origin/main HEAD
set -euo pipefail

base="${1:?usage: app-changed.sh <base> <head>}"
head="${2:?usage: app-changed.sh <base> <head>}"

# Anything we can't compare (a new branch, a missing commit) is built.
if [[ "$base" =~ ^0+$ ]] || ! git cat-file -e "$base^{commit}" 2>/dev/null; then
  echo true
  exit 0
fi

# Compare from where the two diverged, so changes that landed on the base
# meanwhile (a pull request's target moving on) don't count.
base="$(git merge-base "$base" "$head")"

# Paths that never go into the app. LICENSES/ is packaged, so it isn't here.
not_app='^(site/|docs/|\.github/workflows/pages\.yml$|[^/]+\.md$)'

if git diff --name-only "$base" "$head" | grep -Evq "$not_app"; then
  echo true
else
  echo false
fi
