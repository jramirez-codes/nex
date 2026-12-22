#!/usr/bin/env bash
# Keeps the code easy to find your way around: no tracked source file reaches 600 lines, and no
# folder holds 12 or more of them (sub-folders count on their own). Prints what breaks a rule
# and exits 1. When it fails, split by what the code is about, not into numbered pieces: see
# "Code conventions" in CONTRIBUTING.md.
set -euo pipefail

MAX_LINES=599
MAX_FILES=11

# What the rules leave out: generated code and vendored files only, one per line between the
# END marks, as
#   <path of a file, or of a folder ending in />  <why>
# A file listed here counts neither for its own length nor towards its folder. An entry without
# a reason, or matching no source file, is an error (exit 2).
allowlist() {
  cat <<'END'
END
}

# Stylesheets, markup and data aren't listed: they sit beside the code they belong to.
SOURCE='\.(rs|kt|kts|java|swift|c|h|cpp|m|mm|sh|py|js|mjs|cjs|jsx|ts|mts|tsx|wgsl|glsl|frag|vert)$'

cd "$(dirname "$0")/.."

entries=()
used=()
while read -r path why; do
  [ -n "$path" ] || continue
  if [ -z "$why" ]; then
    echo "check-layout: the allowlist entry $path needs a reason" >&2
    exit 2
  fi
  entries+=("$path")
  used+=(no)
done < <(allowlist)

# Whether an allowlist entry covers file $1; marks each one that does as used.
allowed() {
  local i entry found=1
  for ((i = 0; i < ${#entries[@]}; i++)); do
    entry=${entries[i]}
    if [[ $1 == "$entry" || ($entry == */ && $1 == "$entry"*) ]]; then
      used[i]=yes
      found=0
    fi
  done
  return $found
}

# A source file by its extension, or a script without one (it starts with `#!`).
is_source() {
  local name=${1##*/} start=
  [[ $name =~ $SOURCE ]] && return 0
  [[ $name == *.* ]] && return 1
  LC_ALL=C IFS= read -r -n 2 start <"$1" || true
  [ "$start" = '#!' ]
}

# Each as ./path, so awk can't take a name with a `=` in it for a variable.
files=()
while IFS= read -r -d '' file; do
  # Not a deleted file, nor a link to one that is counted where it is.
  if [ ! -f "$file" ] || [ -L "$file" ]; then continue; fi
  if is_source "$file" && ! allowed "$file"; then
    files+=("./$file")
  fi
done < <(git ls-files -z)

for ((i = 0; i < ${#entries[@]}; i++)); do
  if [ "${used[i]}" = no ]; then
    echo "check-layout: the allowlist entry ${entries[i]} matches no source file (a folder ends in /)" >&2
    exit 2
  fi
done
if [ ${#files[@]} -eq 0 ]; then
  echo "check-layout: found no source files" >&2
  exit 2
fi

# awk counts a last line without a newline too, which `wc -l` doesn't.
long=$(printf '%s\0' "${files[@]}" | LC_ALL=C xargs -0 awk -v max="$MAX_LINES" '
  { lines[FILENAME] = FNR }
  END { for (f in lines) if (lines[f] > max) printf "  %s: %d lines\n", substr(f, 3), lines[f] }
' | sort)
crowded=$(printf '%s\n' "${files[@]%/*}" | sort | uniq -c | awk -v max="$MAX_FILES" '
  { count = $1; sub(/^ *[0-9]+ /, ""); sub(/^\.\//, "") }
  count > max { printf "  %s/: %d files\n", $0, count }
')

if [ -n "$long" ]; then
  printf 'Source files over %s lines:\n%s\n' "$MAX_LINES" "$long"
fi
if [ -n "$crowded" ]; then
  printf 'Folders with more than %s source files:\n%s\n' "$MAX_FILES" "$crowded"
fi
if [ -n "$long$crowded" ]; then exit 1; fi
echo "Layout ok: ${#files[@]} source files, none over $MAX_LINES lines, no folder over $MAX_FILES files."
