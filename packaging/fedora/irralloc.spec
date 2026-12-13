%global debug_package %{nil}
# The driver supplies combined full LTO and the mandatory compiler policy.
%global _lto_cflags %{nil}
# The driver supplies all compiler flags, including Rust's combined-LTO policy.
%undefine _auto_set_build_flags
%bcond_without tests

Name:           irralloc
Version:        1.0.2
Release:        1%{?dist}
Summary:        Type-segregated allocator with native C and C++ interfaces
License:        MIT AND (Apache-2.0 WITH LLVM-exception) AND Unicode-3.0
URL:            https://github.com/Irrevia-Studios/irralloc_dist
Source0:        %{name}-%{version}.tar.gz
ExclusiveArch:  x86_64

BuildRequires:  redhat-rpm-config
BuildRequires:  python3 >= 3.11
BuildRequires:  git
BuildRequires:  clang
BuildRequires:  clang-tools-extra
BuildRequires:  llvm
BuildRequires:  lld
BuildRequires:  polly
BuildRequires:  rust
BuildRequires:  cargo
BuildRequires:  clippy
BuildRequires:  rustfmt
BuildRequires:  rust-src
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  glibc-devel
BuildRequires:  libstdc++-devel
BuildRequires:  glibc-common
BuildRequires:  libz.so.1()(64bit)
%if %{with tests}
BuildRequires:  libsodium
BuildRequires:  libcxx-devel
BuildRequires:  libcxxabi-devel
%endif
Requires:       glibc >= 2.36

%description
irralloc is an x86-64 Linux allocator with typed allocation interfaces and native
C/C++ adapters. This package includes the production shared object, public header
and pkg-config metadata. Applications select it explicitly at link or startup.

%prep
%autosetup -n %{name}-%{version}

%build
# RPM exports this Autoconf setting even when the caller's environment is clean.
unset CONFIG_SITE
export CARGO_NET_OFFLINE=true CONFIG_NATIVE=false CONFIG_RUST_UB_CHECKS=false
export CONFIG_POLLY=true IRRALLOC_CXX_STDLIB=libstdc++
BUILD_DIR=builds/package python3 build.py

%install
python3 packaging/install.py --build-dir builds/package --pkgdir "%{buildroot}" \
    --libdir "%{_libdir}" --system-licenses fedora

%check
%if %{with tests}
unset CONFIG_SITE
export CARGO_NET_OFFLINE=true CONFIG_NATIVE=false CONFIG_RUST_UB_CHECKS=false
export CONFIG_POLLY=true IRRALLOC_CXX_STDLIB=libstdc++
python3 packaging/check.py --build-dir builds/package
%endif

%files
%license %{_datadir}/licenses/irralloc
%doc %{_docdir}/irralloc/README
%{_libdir}/libirralloc.so
%{_includedir}/irralloc.h
%{_libdir}/pkgconfig/irralloc.pc

%changelog
* Sat Nov 28 2026 randomhydrosol <randomhydrosol@glassrom.org> - 1.0.0-1
- Set the package version to 1.0.0.

* Wed Nov 11 2026 randomhydrosol <randomhydrosol@glassrom.org> - 0.1.0-1
- Add a production source-tree package with offline Cargo builds and native checks.
