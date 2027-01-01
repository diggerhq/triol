#!/bin/bash
# Run the exact I05-2 implementation without a second, drifting parser.
set -euo pipefail
root=$(realpath "$(dirname "$0")/../..")
rev=e7eaa63b9fc89b5db43ca8c56fb186baa146af18
script=$(mktemp)
trap 'rm -f "$script"' EXIT
git -C "$root" show "$rev:research/zsh-build/imports.py" > "$script" || {
    echo "Fetch I05-2 first: git fetch origin $rev" >&2
    exit 1
}
echo "fa603a21df1fad6f5357687cc63f06e37c378d1fb0201d40f6b4306d776e867b  $script" | sha256sum -c --status
python3 -I "$script" "$@"
