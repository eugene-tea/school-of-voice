#!/bin/bash
# Adds one commit to `master`, the branch of releases. `master` shares no history with `dev`:
# each of its commits is one release (or one change to the repository's own pages), made from
# `dev`'s files, so `git log master` reads as the list of releases.
#
#   scripts/master-commit.sh release X.Y.Z "X.Y.Z: what a user notices, in a few words"
#       master's next commit gets dev's files as they are; the message body is CHANGELOG.md's
#       section for X.Y.Z. Run it at step 7 of docs/RELEASING.md, then tag that commit. The
#       first release makes the branch: a commit with no parent. For a patch, RELEASE_BRANCH
#       names the branch whose files it is, in place of dev (docs/RELEASING.md, "A patch").
#
#   scripts/master-commit.sh repo "Repository: what changed" PATH...
#       master keeps its release files and takes only the given files or folders from dev,
#       such as .github (the accessibility page, workflows). GitHub reads some of those from
#       the default branch, so a change to them may have to reach master between releases.
#       The message body comes on stdin: what changed, as CHANGELOG lines ("- ..."), so
#       every commit on master says its scope of work.
#
# Only the local `master` moves; pushing it is a separate step. `dev`, the files in this
# folder and what is staged are read and never changed.
set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"

# The branches by their full names: a tag called dev or master must not stand in for one.
dev=refs/heads/dev
master=refs/heads/master

fail() { echo "$*" >&2; exit 1; }
have_master() { git rev-parse --verify --quiet "$master" >/dev/null; }

kind=${1:-}
case "$kind" in
  release | repo)
    git rev-parse --verify --quiet "$dev" >/dev/null || fail "there is no dev branch in this clone"
    # A branch that moves under a checkout leaves that checkout's files looking like changes
    # that undo the release.
    checkouts=$(git worktree list --porcelain)
    if grep -qxF "branch $master" <<<"$checkouts"; then
      fail "master is checked out (git worktree list): switch that folder to another branch first"
    fi
    ;;
esac

case "$kind" in
  release)
    version=${2:?version, e.g. 0.0.1}
    subject=${3:?subject line}
    from=${RELEASE_BRANCH:-dev}
    dev=refs/heads/$from
    git rev-parse --verify --quiet "$dev" >/dev/null || fail "there is no branch $from in this clone"
    cargo=$(git show "$dev:Cargo.toml")
    built=$(sed -n 's/^version = "\(.*\)"$/\1/p' <<<"$cargo" | sed -n 1p)
    [ "$built" = "$version" ] || fail "Cargo.toml on $from has version ${built:-none}, not $version"
    if git rev-parse --verify --quiet "refs/tags/v$version" >/dev/null; then
      fail "v$version is tagged already: a release is one commit"
    fi
    body=$(awk -v v="$version" '$0 ~ "^## "v"( |$)" {on=1; next} on && /^## / {exit} on' \
      <(git show "$dev:CHANGELOG.md") | sed -e '/./,$!d')
    [ -n "$body" ] || fail "CHANGELOG.md on $from has no section for $version"
    tree=$(git rev-parse "$dev^{tree}")
    message=$(printf '%s\n\n%s\n' "$subject" "$body")
    ;;
  repo)
    subject=${2:?subject line}
    shift 2
    [ $# -gt 0 ] || { echo "name the paths to take from dev" >&2; exit 2; }
    have_master || fail "there is no master yet: the first release makes it"
    [ -t 0 ] && { echo "the message body comes on stdin (CHANGELOG-style lines)" >&2; exit 2; }
    body=$(sed -e '/./,$!d')
    [ -n "$body" ] || fail "the message body is empty; say what changed"
    # An index of its own: what is staged in this folder stays as it is.
    index=$(mktemp)
    trap 'rm -f "$index"' EXIT
    export GIT_INDEX_FILE=$index
    git read-tree "$master"
    for path in "$@"; do
      path=${path%/}
      git -c core.quotePath=false ls-files -- "$path" | while IFS= read -r file; do
        git update-index --force-remove -- "$file"
      done
      git -c core.quotePath=false ls-tree -r --full-tree "$dev" -- "$path" |
        awk -F'\t' '{split($1, m, " "); print m[1] "," m[3] "," $2}' |
        while IFS=, read -r mode sha file; do
          git update-index --add --cacheinfo "$mode,$sha,$file"
        done
    done
    tree=$(git write-tree)
    unset GIT_INDEX_FILE
    message=$(printf '%s\n\n%s\n' "$subject" "$body")
    ;;
  *)
    sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac

if have_master; then
  parent=$(git rev-parse "$master")
  if [ "$tree" = "$(git rev-parse "$parent^{tree}")" ]; then
    fail "master already has these files; nothing to commit"
  fi
  commit=$(printf '%s\n' "$message" | git commit-tree "$tree" -p "$parent")
  git update-ref "$master" "$commit" "$parent"
else
  commit=$(printf '%s\n' "$message" | git commit-tree "$tree")
  # Made only if it is still not there.
  git update-ref "$master" "$commit" ""
fi
git log -1 --format='%h %s' "$master"
if [ "$kind" = release ]; then
  echo "$from's files as of $(git rev-parse --short=9 "$dev"): the commit the DMG was built from, as its About panel says"
fi
