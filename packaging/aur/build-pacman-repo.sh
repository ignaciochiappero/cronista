#!/usr/bin/env bash
# Builds the Arch package for a release tag and a one-package pacman repository
# (`cronista.db`, `cronista.files`, the .pkg.tar.zst) in OUTDIR, ready to be uploaded to
# the rolling `pacman` GitHub release, which is what users point pacman.conf at.
#
# Usage: packaging/aur/build-pacman-repo.sh v1.4.0 dist
#
# Run it as a normal user (makepkg refuses root) on Arch, with the package's depends and
# makedepends already installed, plus pacman-contrib (for updpkgsums); CI does this in an
# archlinux:base-devel container.
#
# What it does NOT do: upload anything, sign packages or the database (users add the repo
# with SigLevel = Optional TrustAll; integrity rests on HTTPS from GitHub), or keep older
# versions (the database only lists the package built here).
set -euo pipefail

tag="${1:?usage: $0 <tag, e.g. v1.4.0> <outdir>}"
outdir="${2:?usage: $0 <tag> <outdir>}"
version="${tag#v}"
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$outdir"
outdir="$(cd "$outdir" && pwd)" # absolute before we cd into the work directory

if [[ $EUID -eq 0 ]]; then
  echo "error: run as a normal user; makepkg refuses to build as root" >&2
  exit 1
fi
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "error: tag '$tag' is not vMAJOR.MINOR.PATCH" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "$here/PKGBUILD" "$work/"
cd "$work"

# The committed PKGBUILD may lag behind the tag; build exactly the tag requested.
sed -i "s/^pkgver=.*/pkgver=$version/; s/^pkgrel=.*/pkgrel=1/" PKGBUILD
updpkgsums
makepkg -f --noconfirm

pkg="$(ls cronista-"$version"-*.pkg.tar.zst)"
cp "$pkg" "$outdir/"
cd "$outdir"
rm -f cronista.db* cronista.files*
repo-add cronista.db.tar.gz "$pkg"
# repo-add makes cronista.db/.files symlinks; release assets cannot be links, and pacman
# downloads `<repo>.db`, so replace the links with real copies.
for f in db files; do
  rm -f "cronista.$f"
  cp "cronista.$f.tar.gz" "cronista.$f"
done
ls -l "$outdir"
