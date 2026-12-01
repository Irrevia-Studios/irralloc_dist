#!/bin/sh
set -eu

# The disposable VM selects a regular file pattern before this container starts.
# Linux then honors the inherited zero limit instead of invoking a pipe collector.
if [ "$(cat /proc/sys/kernel/core_pattern)" != core ]; then
  printf '%s\n' 'The hosted VM must select core_pattern=core before container startup.' >&2
  exit 1
fi
ulimit -c 0
test "$(ulimit -H -c)" = 0
printf '%s\n' 'Core policy verified: regular file pattern, zero hard limit.'

case "$DISTRO" in
  arch)
    pacman -Syu --noconfirm --needed git python curl gnupg tar xz zstd gcc make binutils pkgconf libsodium zlib libc++ libc++abi licenses fakeroot shadow util-linux
    pacman -Scc --noconfirm
    ;;
  fedora)
    dnf -y --setopt=keepcache=False install git python3 curl-minimal ca-certificates gnupg2 tar xz zstd gcc gcc-c++ make binutils pkgconf-pkg-config libsodium-devel zlib-devel libcxx-devel libcxxabi-devel rpm-build redhat-rpm-config cpio
    dnf clean all
    ;;
  debian|ubuntu)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends git python3 curl ca-certificates gnupg tar xz-utils zstd build-essential binutils pkgconf libsodium-dev zlib1g-dev libc++-dev libc++abi-dev debhelper fakeroot dpkg-dev
    apt-get clean
    rm -rf /var/lib/apt/lists/*
    ;;
  *) exit 1 ;;
esac

exec python3 .github/ci/container.py --inside "$CI_SUITE" "$DISTRO"
