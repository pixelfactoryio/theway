#!/bin/sh
# Installs theway: downloads the release binary for this machine, checks it against the release's SHA256SUMS, then
# runs `theway install` with this script's arguments.
#
#   curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | sh
#   curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | sh -s -- --home <path>
#
# THEWAY_VERSION=X.Y.Z installs that release instead of the latest one.
set -eu

fail() {
  echo "theway: $*" >&2
  exit 1
}

os="$(uname -s)"
arch="$(uname -m)"
case "$os $arch" in
  "Darwin arm64" | "Darwin aarch64") target=aarch64-apple-darwin ;;
  "Darwin x86_64") target=x86_64-apple-darwin ;;
  "Linux x86_64" | "Linux amd64") target=x86_64-unknown-linux ;;
  "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux ;;
  *) fail "no binary for $os $arch" ;;
esac

# On Linux, the libc picks the build as rustup does: musl when `ldd --version` says so, glibc otherwise, also when
# there is no `ldd`. musl's `ldd --version` exits 1, so its status is not read.
if [ "$os" = Linux ]; then
  libc="$(ldd --version 2>&1)" || true
  case "$libc" in
    *musl*) target="$target-musl" ;;
    *) target="$target-gnu" ;;
  esac
fi

for tool in curl tar; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is required"
done
if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1"; }
elif command -v shasum >/dev/null 2>&1; then
  sha256() { shasum -a 256 "$1"; }
else
  fail "sha256sum or shasum is required"
fi

if [ -n "${THEWAY_VERSION:-}" ]; then
  base="https://github.com/pixelfactoryio/theway/releases/download/v$THEWAY_VERSION"
else
  base="https://github.com/pixelfactoryio/theway/releases/latest/download"
fi
archive="theway-$target.tar.gz"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM

download() {
  curl -fsSL -o "$tmp/$1" "$base/$1" ||
    fail "$base/$1 was not found; a release may be publishing, try again in a few minutes"
}
download "$archive"
download SHA256SUMS

expected="$(awk -v f="$archive" '$2 == f || $2 == "*" f { print $1; exit }' "$tmp/SHA256SUMS")"
actual="$(sha256 "$tmp/$archive" | awk '{ print $1 }')"
if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
  fail "checksum mismatch for $archive"
fi

tar -xzf "$tmp/$archive" -C "$tmp"

# Piped into sh, stdin is the script itself: install reads its answers from the terminal when there is one.
status=0
if (: </dev/tty) 2>/dev/null; then
  "$tmp/theway" install "$@" </dev/tty || status=$?
else
  "$tmp/theway" install "$@" || status=$?
fi
exit "$status"
