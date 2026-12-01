# Copyright 2026 irralloc contributors
# Distributed under the terms of the MIT license

EAPI=8
PYTHON_COMPAT=( python3_{11..14} )
LLVM_COMPAT=( 23 )
inherit git-r3 llvm-r2 multilib python-any-r1

DESCRIPTION="Type-segregated allocator with native C and C++ interfaces"
HOMEPAGE="https://github.com/Irrevia-Studios/irralloc_dist"
EGIT_REPO_URI="https://github.com/Irrevia-Studios/irralloc_dist.git"
EGIT_BRANCH="master"
LICENSE="MIT Apache-2.0-with-LLVM-exceptions Unicode-3.0"
SLOT="0"
KEYWORDS=""
IUSE="test"
RESTRICT="!test? ( test )"

RDEPEND=">=sys-libs/glibc-2.36 sys-devel/gcc[cxx]"
DEPEND="${RDEPEND}"
BDEPEND="${PYTHON_DEPS}
	dev-vcs/git
	dev-lang/rust[clippy,rustfmt,rust-src]
	$(llvm_gen_dep '
		llvm-core/clang:${LLVM_SLOT}[extra]
		llvm-core/llvm:${LLVM_SLOT}
		llvm-core/lld:${LLVM_SLOT}
		llvm-core/polly:${LLVM_SLOT}
	')
	sys-libs/zlib
	test? (
		dev-libs/libsodium
		$(llvm_gen_dep '
			llvm-runtimes/libcxx:${LLVM_SLOT}
			llvm-runtimes/libcxxabi:${LLVM_SLOT}
		')
	)"

src_compile() {
	llvm_cbuild_setup
	export CARGO_NET_OFFLINE=true
	export CONFIG_NATIVE=false CONFIG_RUST_UB_CHECKS=false CONFIG_POLLY=true
	export IRRALLOC_CXX_STDLIB=libstdc++
	export CC=clang CXX=clang++ LD=ld.lld AR=llvm-ar
	BUILD_DIR="${WORKDIR}/build" "${PYTHON}" build.py || die "Allocator build failed"
}

src_install() {
	local license_repo
	license_repo=$(portageq get_repo_path "${EROOT}" gentoo) || die
	export IRRALLOC_GENTOO_LICENSE_DIR="${license_repo}/licenses"
	"${PYTHON}" packaging/install.py --build-dir "${WORKDIR}/build" \
		--pkgdir "${D}" --libdir "/usr/$(get_libdir)" \
		--system-licenses gentoo || die "Package staging failed"
}

src_test() {
	llvm_cbuild_setup
	export CC=clang CXX=clang++ LD=ld.lld AR=llvm-ar
	"${PYTHON}" packaging/check.py --build-dir "${WORKDIR}/build" || die "Allocator checks failed"
}
