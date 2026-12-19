#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $(uname -m) == x86_64 ]] || exit 1
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "v$version" ]]; then
    echo "Expected tag v$version" >&2
    exit 1
fi

pnpm --dir web build
CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --locked --release
output="$PWD/target/dist"
archive="ogive-$version-x86_64-linux.tar.gz"
mkdir -p "$output/ogive-bin"
tar --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" \
    -czf "$output/$archive" README.md LICENSE -C target/release ogive
digest=$(sha256sum "$output/$archive" | cut -d ' ' -f1)
printf '%s  %s\n' "$digest" "$archive" > "$output/$archive.sha256"

pkgdir_src="$PWD/packaging/ogive-bin"
pkgbuild="$pkgdir_src/PKGBUILD"
sed -i -E "s/^pkgver=.*/pkgver=$version/; s/^sha256sums=.*/sha256sums=('$digest')/" "$pkgbuild"
(
    cd "$pkgdir_src"
    if command -v makepkg >/dev/null; then
        makepkg --printsrcinfo > .SRCINFO
    else
        CARCH=x86_64 bash -eu -c '
            source ./PKGBUILD
            printf "pkgbase = %s\n" "$pkgname"
            for field in pkgdesc pkgver pkgrel url arch license depends optdepends provides conflicts options source sha256sums; do
                if [[ -v $field ]]; then
                    values="$field[@]"
                    printf "\t$field = %s\n" "${!values}"
                fi
            done
            printf "\npkgname = %s\n" "$pkgname"
        ' > .SRCINFO
    fi
)
mkdir -p "$output/ogive-bin"
cp "$pkgbuild" "$pkgdir_src/.SRCINFO" "$output/ogive-bin/"
(
    cd "$output/ogive-bin"
    tar -czf "$output/ogive-bin-$version-aur.tar.gz" PKGBUILD .SRCINFO
)
printf 'Release files in %s\n' "$output"
