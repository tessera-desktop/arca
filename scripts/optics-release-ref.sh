#!/bin/sh
# Print the single Optics Git release tag pinned by a workspace Cargo.toml.
#
# Invariants enforced (fail closed, exit 1):
#   1. At least one Optics dependency is declared in the manifest.
#   2. Every `optics-*` dependency (and every line referencing the Optics Git
#      repository) specifies `git = "https://github.com/ming2k/optics"` and an
#      explicit `tag = "v..."` — rejecting accidental path, branch, or rev pins.
#   3. Every Optics dependency resolves to the exact same release tag.
set -eu

manifest=${1:-Cargo.toml}
optics_repo='https://github.com/ming2k/optics'

if [ ! -f "$manifest" ]; then
    printf 'error: manifest not found: %s\n' "$manifest" >&2
    exit 1
fi

# Collect every non-comment dependency line that declares an `optics-*` key or
# references the Optics repository, regardless of its inline fields.
optics_lines=$(
    awk -v repo="$optics_repo" '
        /^[[:space:]]*#/ { next }
        /^[[:space:]]*optics-[a-zA-Z0-9_-]*[[:space:]]*=/ || index($0, repo) > 0 {
            print
        }
    ' "$manifest"
)

total_count=$(printf '%s\n' "$optics_lines" | sed '/^$/d' | wc -l)
if [ "$total_count" -lt 1 ]; then
    printf 'error: no Optics dependencies found in %s\n' "$manifest" >&2
    exit 1
fi

refs=$(
    printf '%s\n' "$optics_lines" | sed -n \
        's/^[[:space:]]*optics-[a-zA-Z0-9_-]*[[:space:]]*=[[:space:]]*{ .*git = "https:\/\/github\.com\/ming2k\/optics".*tag = "\(v[^"]*\)".* }$/\1/p'
)
tagged_count=$(printf '%s\n' "$refs" | sed '/^$/d' | wc -l)

if [ "$tagged_count" -ne "$total_count" ]; then
    printf 'error: %s of %s Optics dependencies in %s are missing a pinned git tag on %s\n' \
        "$((total_count - tagged_count))" "$total_count" "$manifest" "$optics_repo" >&2
    exit 1
fi

unique_refs=$(printf '%s\n' "$refs" | sed '/^$/d' | sort -u)
unique_count=$(printf '%s\n' "$unique_refs" | sed '/^$/d' | wc -l)

if [ "$unique_count" -ne 1 ]; then
    printf 'error: Optics dependencies in %s do not share one release tag:\n%s\n' \
        "$manifest" "$unique_refs" >&2
    exit 1
fi

printf '%s\n' "$unique_refs"
