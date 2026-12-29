#!/usr/bin/env bash
#
# Differential parity harness: runs an oracle (an earlier dotsync, the Go
# binary of v0.6.1 or the Ruby gem) and this checkout's binary against
# IDENTICAL fixtures, then diffs what each printed and the trees each left
# behind (path + type + mode + content hash + symlink target). Any difference
# is a parity regression of the plain line output or of what a run writes.
#
# Two departures are deliberate (ADR 0015) and are written out of the oracle's
# output, each by its exact shape: the colour codes it puts around variable
# names whatever the terminal, and the backup it announces when a pull
# overwrites nothing, in the scenarios marked `overwrites-nothing`.
#
# `status` is not compared: piped, it prints the drift where the oracle prints
# the options and the mappings (ADR 0017).
#
# This is a LOCAL tool, not part of the gate: it needs an oracle binary.
#
# Usage:  DOTSYNC_ORACLE=/path/to/older/dotsync script/parity.sh

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

ORACLE="${DOTSYNC_ORACLE:-dotsync}"
if ! command -v "$ORACLE" >/dev/null 2>&1; then
  echo "error: oracle '$ORACLE' not found (set DOTSYNC_ORACLE)." >&2
  exit 2
fi
( cd "$ROOT" && cargo build --quiet )
NEW="$ROOT/target/debug/dotsync"

# run_engine <bin> <dir> <args...>: deterministic environment, output with the
# fixture's own path and the backup timestamp written out of it.
run_engine() {
  local bin="$1" dir="$2"
  shift 2
  ( cd "$dir" && DOTSYNC_NO_CACHE=1 DOTSYNC_NO_UPDATE_CHECK=1 NO_COLOR=1 \
      HOME="$dir/home" XDG_DATA_HOME="$dir/xdg" XDG_CONFIG_HOME="$dir/cfg" \
      XDG_STATE_HOME="$dir/state" ROOT="$dir" \
      "$bin" "$@" -c "$dir/config.toml" 2>&1 </dev/null || true ) |
    sed -e "s|/private$dir|<root>|g" -e "s|$dir|<root>|g" \
        -e 's|backups/[0-9]\{14\}|backups/<stamp>|g'
}

# snapshot <dir> -> normalized, sorted description of both trees.
snapshot() {
  ( cd "$1" && find local remote \( -type f -o -type l \) 2>/dev/null | LC_ALL=C sort | while read -r f; do
      if [ -L "$f" ]; then
        printf '%s\tsymlink\t%s\n' "$f" "$(readlink "$f")"
      else
        printf '%s\tfile\t%s\t%s\n' "$f" "$(stat -f '%Lp' "$f" 2>/dev/null || stat -c '%a' "$f")" "$(shasum -a 256 "$f" | awk '{print $1}')"
      fi
    done )
}

PASS=0
FAIL=0

# departures <kind> <file>: the oracle's output less the deliberate departures.
# An `overwrites-nothing` scenario must hold the announcement it drops.
departures() {
  local esc=$'\033'
  sed "s/$esc\[38;5;104m\(\$[A-Za-z0-9_]*\)$esc\[0m/\1/g" "$2" >"$2.plain"
  if [ "$1" = overwrites-nothing ]; then
    grep -q '^Backup created:$' "$2.plain" || { echo "the oracle announced no backup"; return; }
    sed '/^Backup created:$/,/backups\/<stamp>$/d' "$2.plain"
  else
    cat "$2.plain"
  fi
}

# overwrites_nothing <name> <setup-fn> <args...>: a pull of new files alone.
overwrites_nothing() { KIND=overwrites-nothing scenario "$@"; }

# scenario <name> <setup-fn> <args...>: one invocation, compared on output
# and on the trees it leaves.
scenario() {
  local name="$1" setup="$2"
  shift 2
  local odir="$WORK/$name/oracle/w" ndir="$WORK/$name/new/w"
  mkdir -p "$odir/home" "$ndir/home"
  "$setup" "$odir"
  "$setup" "$ndir"
  run_engine "$ORACLE" "$odir" "$@" >"$WORK/$name.oracle.out"
  run_engine "$NEW" "$ndir" "$@" >"$WORK/$name.new.out"
  if diff <(departures "${KIND:-same}" "$WORK/$name.oracle.out") "$WORK/$name.new.out" >"$WORK/$name.diff" &&
     diff <(snapshot "$odir") <(snapshot "$ndir") >>"$WORK/$name.diff"; then
    printf '  PASS  %s\n' "$name"
    PASS=$((PASS + 1))
  else
    printf '  FAIL  %s\n' "$name"
    sed 's/^/        /' "$WORK/$name.diff"
    FAIL=$((FAIL + 1))
  fi
}

pull_config() { # <dir> <extra toml lines>
  cat >"$1/config.toml" <<TOML
[[pull.mappings]]
src = "$1/remote"
dest = "$1/local"
$2
TOML
}

setup_force() {
  local d="$1"
  mkdir -p "$d/remote/fold" "$d/local/fold"
  printf 'new\n' >"$d/remote/fold/keep.txt"
  printf 'added\n' >"$d/remote/fold/added.txt"
  printf 'old\n' >"$d/local/fold/keep.txt"
  printf 'stale\n' >"$d/local/fold/removed.txt"
  pull_config "$d" "force = true"
}

setup_only() {
  local d="$1"
  mkdir -p "$d/remote/bundle" "$d/remote/cabal" "$d/local"
  printf 'bundle\n' >"$d/remote/bundle/config"
  printf 'other\n' >"$d/remote/bundle/other.txt"
  printf 'cabal\n' >"$d/remote/cabal/config"
  pull_config "$d" 'only = ["bundle/config"]'
}

setup_ignore() {
  local d="$1"
  mkdir -p "$d/remote/keep" "$d/remote/skip" "$d/local"
  printf 'a\n' >"$d/remote/keep/a.txt"
  printf 'b\n' >"$d/remote/skip/b.txt"
  printf 'c\n' >"$d/remote/top.txt"
  pull_config "$d" 'ignore = ["skip", "top.txt"]'
}

setup_symlink() {
  local d="$1"
  mkdir -p "$d/remote" "$d/local"
  printf 'target\n' >"$d/remote/real.txt"
  ln -s real.txt "$d/remote/rel_link"
  ln -s /nonexistent/path "$d/remote/broken_link"
  pull_config "$d" "force = true"
}

setup_glob() {
  local d="$1"
  mkdir -p "$d/remote" "$d/local"
  printf 'brew\n' >"$d/remote/local.brew.plist"
  printf 'notes\n' >"$d/remote/local.notes.plist"
  printf 'apple\n' >"$d/remote/com.apple.finder.plist"
  pull_config "$d" 'only = ["local.*.plist"]'
}

# A two-way configuration with a file mapping, a hook, an invalid mapping and
# a mode worth keeping.
setup_sync() {
  local d="$1"
  mkdir -p "$d/local/app/sub" "$d/remote/app" "$d/local/bin" "$d/remote/bin"
  printf 'one\n' >"$d/local/app/a.conf"
  printf 'uno\n' >"$d/remote/app/a.conf"
  printf 'deep\n' >"$d/local/app/sub/deep.conf"
  printf 'only-remote\n' >"$d/remote/app/r.conf"
  printf '#!/bin/sh\n' >"$d/local/bin/tool"
  chmod 755 "$d/local/bin/tool"
  printf 'f\n' >"$d/local/single"
  printf 'g\n' >"$d/remote/single"
  cat >"$d/config.toml" <<TOML
[[sync.mappings]]
local = "\$ROOT/local/app"
remote = "\$ROOT/remote/app"
hooks = { post_sync = "true {files}", post_pull = ["echo failing >&2; exit 2"] }

[[sync.mappings]]
local = "\$ROOT/local/bin"
remote = "\$ROOT/remote/bin"
force = true
ignore = ["cache"]

[[sync.mappings]]
local = "\$ROOT/local/single"
remote = "\$ROOT/remote/single"

[[sync.mappings]]
local = "\$ROOT/local/missing"
remote = "\$ROOT/remote/missing"
TOML
}

echo "dotsync parity: oracle ($("$ORACLE" --version 2>&1 | head -1)) vs this checkout"
scenario force setup_force pull --apply --yes
overwrites_nothing only setup_only pull --apply --yes
overwrites_nothing ignore setup_ignore pull --apply --yes
overwrites_nothing symlink setup_symlink pull --apply --yes
overwrites_nothing glob setup_glob pull --apply --yes
scenario force-preview setup_force pull -v
scenario sync-push-preview setup_sync push -v
scenario sync-pull-preview setup_sync pull
scenario sync-push-apply setup_sync push --apply --yes
scenario sync-pull-apply setup_sync pull --apply --yes -v
scenario sync-pull-quiet setup_sync pull --apply --yes --quiet
scenario sync-force-hooks setup_sync push --apply --yes --force-hooks --quiet

echo "----"
echo "parity: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
