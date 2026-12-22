#!/usr/bin/env bash
# Keeps the code easy to find your way around: no tracked source file reaches 600 lines, and no
# folder holds 12 or more of them (sub-folders count on their own). Prints what breaks a rule
# and exits 1. When it fails, split by what the code is about, not into numbered pieces: see
# "Code conventions" in CONTRIBUTING.md.
set -euo pipefail

MAX_LINES=599
MAX_FILES=11

# What the rules leave out: generated code and vendored files only, one per line, as
#   <path of a file, or of a folder ending in />  <why>
# A file listed here counts neither for its own length nor towards its folder.
ALLOWED='
'

# Stylesheets, markup and data aren't listed: they sit beside the code they belong to.
SOURCE='\.(rs|kt|kts|java|swift|c|h|cpp|m|mm|sh|py|js|mjs|cjs|jsx|ts|mts|tsx|wgsl|glsl|frag|vert)$'

cd "$(dirname "$0")/.."

while read -r path why; do
  if [ -n "$path" ] && [ -z "$why" ]; then
    echo "check-layout: the allowlist entry $path needs a reason" >&2
    exit 2
  fi
done <<<"$ALLOWED"

allowed() {
  local path why
  while read -r path why; do
    case $path in
      '') ;;
      */) [[ $1 == "$path"* ]] && return 0 ;;
      *) [[ $1 == "$path" ]] && return 0 ;;
    esac
  done <<<"$ALLOWED"
  return 1
}

# A source file by its extension, or a script without one (it starts with `#!`).
is_source() {
  local name=${1##*/} start=
  [[ $name =~ $SOURCE ]] && return 0
  [[ $name == *.* ]] && return 1
  LC_ALL=C IFS= read -r -n 2 start <"$1" || true
  [ "$start" = '#!' ]
}

files=()
while IFS= read -r -d '' file; do
  # Not a deleted file, nor a link to one that is counted where it is.
  if [ ! -f "$file" ] || [ -L "$file" ]; then continue; fi
  if is_source "$file" && ! allowed "$file"; then
    files+=("$file")
  fi
done < <(git ls-files -z)

if [ ${#files[@]} -eq 0 ]; then
  echo "check-layout: found no source files" >&2
  exit 2
fi

long=$(for file in "${files[@]}"; do
  lines=$(wc -l <"$file")
  if [ "$lines" -gt "$MAX_LINES" ]; then echo "  $file: $((lines)) lines"; fi
done)
crowded=$(for file in "${files[@]}"; do dirname "$file"; done | sort | uniq -c |
  while read -r count folder; do
    if [ "$count" -gt "$MAX_FILES" ]; then echo "  $folder/: $count files"; fi
  done)

if [ -n "$long" ]; then
  printf 'Source files over %s lines:\n%s\n' "$MAX_LINES" "$long"
fi
if [ -n "$crowded" ]; then
  printf 'Folders with more than %s source files:\n%s\n' "$MAX_FILES" "$crowded"
fi
if [ -n "$long$crowded" ]; then exit 1; fi
echo "Layout ok: ${#files[@]} source files, none over $MAX_LINES lines, no folder over $MAX_FILES files."
