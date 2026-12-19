#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
shopt -s globstar nullglob

files=(./*.md docs/**/*.md)
if [ "${#files[@]}" -eq 0 ]; then
    echo "no markdown files found" >&2
    exit 1
fi

perl -MFile::Basename=dirname -MCwd=abs_path -ne '
    BEGIN { $root = abs_path(".") . "/" }
    if (/^```/) {
        $in_fence = !$in_fence;
        next;
    }
    next if $in_fence;
    while (/\]\(([^)]+)\)/g) {
        $target = $1;
        next if $target =~ m{^(?:https?://|mailto:|#)};
        $target =~ s/[?#].*$//;
        $path = abs_path(dirname($ARGV) . "/" . $target);
        next if $target !~ m{^(?:/|file:)} && defined($path) &&
            index($path, $root) == 0 && -e $path;
        warn "$ARGV:$.: invalid local link: $target\n";
        $failed = 1;
    }
    if (eof) {
        $in_fence = 0;
        close ARGV;
    }
    END { exit 1 if $failed }
' "${files[@]}"

echo "docs check passed (${#files[@]} files)"
