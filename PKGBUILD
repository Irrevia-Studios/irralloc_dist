# Build from the complete source tree containing this file.
pkgname=irralloc
pkgver=1.0.0
pkgrel=2
pkgdesc='Type-segregated allocator with native C and C++ interfaces'
arch=('x86_64')
url='https://github.com/Irrevia-Studios/irralloc_dist'
# Rebuilt Rust input terms; native system terms are inventoried separately.
license=('MIT AND (Apache-2.0 WITH LLVM-exception) AND Unicode-3.0')
depends=('glibc>=2.36' 'libstdc++' 'libgcc')
makedepends=('clang' 'llvm' 'lld' 'polly' 'rust' 'rust-src' 'python' 'git' 'zlib')
checkdepends=('libsodium' 'libc++' 'libc++abi')
# The driver applies mandatory combined LTO and hardening before makepkg strips.
options=('!buildflags' '!lto' '!debug')
# The complete local source tree accompanies PKGBUILD; no source is fetched.
source=()
sha256sums=()

# makepkg normally uses ./src, which is the allocator's source directory here.
# Keep its cleanup/output tree outside the supplied Rust sources.
if [[ ${BUILDDIR:-$startdir} -ef $startdir ]]; then
  BUILDDIR="$startdir/builds/makepkg"
fi

_irralloc_profile() {
  export CARGO_NET_OFFLINE=true
  export CONFIG_NATIVE=false CONFIG_RUST_UB_CHECKS=false CONFIG_POLLY=true
  export IRRALLOC_CXX_STDLIB=libstdc++
}

build() {
  cd "$startdir"
  _irralloc_profile
  BUILD_DIR="$srcdir/build" python3 build.py
}

check() {
  cd "$startdir"
  _irralloc_profile
  python3 packaging/check.py --build-dir "$srcdir/build"
}

package() {
  cd "$startdir"
  install -Dm755 "$srcdir/build/libirralloc.so" "$pkgdir/usr/lib/libirralloc.so"
  install -Dm644 include/irralloc.h "$pkgdir/usr/include/irralloc.h"
  install -Dm644 packaging/irralloc.pc "$pkgdir/usr/lib/pkgconfig/irralloc.pc"
  install -Dm644 packaging/README.arch "$pkgdir/usr/share/doc/irralloc/README"
  python3 packaging/install_licenses.py --build-dir "$srcdir/build" --pkgdir "$pkgdir"
}
