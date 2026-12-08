#!/usr/bin/env bash
# Fail if any source file is over the 350-line hard cap.
set -euo pipefail
limit=350
failed=0
while IFS= read -r file; do
  lines=$(wc -l < "$file")
  if (( lines > limit )); then
    printf 'too long: %s (%d lines, cap %d)\n' "$file" "$lines" "$limit" >&2
    failed=1
  fi
done < <(find src -type f \( -name '*.rs' -o -name '*.toml' \) | sort)

if (( failed )); then
  exit 1
fi
echo "all source files are within ${limit} lines"