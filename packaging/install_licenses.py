#!/usr/bin/env python3
"""Install allocator/dependency notices and matching rebuilt-runtime licenses."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from dependency_policy import declared_crates


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    parser.add_argument('--pkgdir', required=True)
    parser.add_argument('--licensedir', default='/usr/share/licenses/irralloc')
    parser.add_argument('--system-licenses', choices=['arch', 'fedora', 'debian', 'gentoo'], default='arch')
    args = parser.parse_args()
    build = Path(args.build_dir).resolve()
    relative = Path(args.licensedir)
    if not relative.is_absolute() or '..' in relative.parts:
        parser.error('--licensedir must be an absolute package path without parent components')
    out = Path(args.pkgdir).resolve() / str(relative).lstrip('/')
    record = []
    components = []

    def copy(source, relative):
        destination = out / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
        destination.chmod(0o644)
        record.append(dict(path=str(relative), sha256=hashlib.sha256(destination.read_bytes()).hexdigest()))

    for name in ['LICENSE', 'third_party.md', 'vendor/PROVENANCE.json', 'vendor/PATCHES.md',
                 'docs/LICENSING.md', 'docs/DISTRIBUTION_LICENSES.md',
                 'vendor/irralloc-siphash/UPSTREAM.json']:
        copy(ROOT / name, Path(name))

    def component(name, manifest, selected, expected, scope):
        data = tomllib.loads(manifest.read_text())['package']
        expression = data['license']
        if expression not in expected:
            raise SystemExit('Review changed license expression for ' + name + ': ' + str(expression))
        components.append(dict(name=name, version=data['version'], scope=scope,
                               declared_license=expression, selected_license=selected,
                               manifest=str(manifest),
                               manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest()))

    mit_alternatives = {'MIT OR Apache-2.0', 'Apache-2.0 OR MIT'}
    for crate in declared_crates().values():
        directory = ROOT / crate['path']
        component(crate['name'], directory / 'Cargo.toml', 'MIT', mit_alternatives,
                  'active local Rust graph; LTO may discard unused code')
        files = [path for path in sorted(directory.iterdir())
                 if path.is_file() and (path.name.startswith('LICENSE') or path.name.startswith('COPYRIGHT'))]
        if not files:
            raise SystemExit('Missing active-crate license texts: ' + crate['name'])
        for path in files:
            copy(path, path.relative_to(ROOT))

    core = json.loads((build / 'core-sysroot.json').read_text())
    library = Path(core['source'])
    # Retain matching notices with the source so packaging needs rust-src but
    # no documentation component or assumption about its installation layout.
    notices = ROOT / 'packaging/rust-notices'
    notice_provenance = json.loads((notices / 'PROVENANCE.json').read_text())
    def rust_revision(version):
        fields = dict(line.split(': ', 1) for line in version.splitlines() if ': ' in line)
        return fields['release'], fields['commit-hash']

    if rust_revision(notice_provenance['rustc']) != rust_revision(core['rustc']):
        raise SystemExit('Refresh runtime notice provenance for the selected Rust compiler')
    for name, expected in notice_provenance['files'].items():
        source = notices / name
        if hashlib.sha256(source.read_bytes()).hexdigest() != expected:
            raise SystemExit('Runtime notice hash mismatch: ' + name)
        copy(source, Path('rust') / name)
    copy(notices / 'PROVENANCE.json', Path('rust/PROVENANCE.json'))
    for name in ['compiler-builtins/LICENSE.txt', 'stdarch/LICENSE-MIT', 'stdarch/LICENSE-APACHE',
                 'portable-simd/LICENSE-MIT', 'portable-simd/LICENSE-APACHE']:
        copy(library / name, Path('rust/library') / name)
    for name, manifest in [('core', 'core/Cargo.toml'),
                           ('core_arch', 'stdarch/crates/core_arch/Cargo.toml'),
                           ('core_simd', 'portable-simd/crates/core_simd/Cargo.toml')]:
        component(name, library / manifest, 'MIT', mit_alternatives,
                  'rebuilt core input; Unicode data has separate Unicode-3.0 terms')
    component('compiler_builtins', library / 'compiler-builtins/compiler-builtins/Cargo.toml',
              'MIT AND (Apache-2.0 WITH LLVM-exception)',
              {'MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0)'},
              'rebuilt pure-Rust runtime input; all conjunctive terms retained')

    # These are references for native headers/startup objects and separately
    # installed shared runtimes. No system implementation is copied into pkgdir.
    gentoo_licenses = Path(os.environ.get('IRRALLOC_GENTOO_LICENSE_DIR',
                                          '/var/db/repos/gentoo/licenses'))
    references = {
        'arch': [
            ('/usr/share/licenses/spdx/GPL-3.0-or-later.txt', 'GPL-3.0-or-later.txt'),
            ('/usr/share/licenses/gcc/RUNTIME.LIBRARY.EXCEPTION', 'GCC-exception-3.1.txt'),
            ('/usr/share/licenses/spdx/LGPL-2.1-or-later.txt', 'LGPL-2.1-or-later.txt'),
        ],
        'gentoo': [
            (str(gentoo_licenses / 'GPL-3+'), 'GPL-3.0-or-later.txt'),
            (str(gentoo_licenses / 'gcc-runtime-library-exception-3.1'), 'GCC-exception-3.1.txt'),
            (str(gentoo_licenses / 'LGPL-2.1+'), 'LGPL-2.1-or-later.txt'),
        ],
        'fedora': [
            ('/usr/share/licenses/gcc/COPYING3', 'GPL-3.0-or-later.txt'),
            ('/usr/share/licenses/gcc/COPYING.RUNTIME', 'GCC-exception-3.1.txt'),
            ('/usr/share/licenses/glibc/COPYING.LIB', 'LGPL-2.1-or-later.txt'),
        ],
    }
    if args.system_licenses == 'debian':
        # Debian retains the runtime exception in gcc-N-base's copyright file.
        # Select the actual external-consumer compiler, not a guessed GCC major.
        tools = json.loads((build / 'toolchain.json').read_text())['tools']
        gcc = tools['EXTERNAL_GCC']['path']
        version = subprocess.check_output([gcc, '-dumpversion'], text=True).strip().split('.')[0]
        if not version.isdecimal():
            raise SystemExit('Cannot identify the selected GCC copyright package')
        references['debian'] = [
            ('/usr/share/common-licenses/GPL-3', 'GPL-3.0-or-later.txt'),
            (f'/usr/share/doc/gcc-{version}-base/copyright', 'GCC-runtime-copyright'),
            ('/usr/share/common-licenses/LGPL-2.1', 'LGPL-2.1-or-later.txt'),
        ]
    for source, relative in references[args.system_licenses]:
        copy(Path(source), Path('system-reference') / relative)
    (out / 'installed-notices.json').write_text(json.dumps(dict(
        format=2, rustc=core['rustc'], active_crates=declared_crates(), files=record,
        system_license_provider=args.system_licenses,
        components=components,
        additional_input_terms=[dict(component='core Unicode data', license='Unicode-3.0')],
        system_references=[
            dict(component='GCC C++ headers and startup/runtime inputs',
                 license='GPL-3.0-or-later WITH GCC-exception-3.1'),
            dict(component='glibc headers/startup inputs and separately installed shared runtime',
                 license='LGPL-2.1-or-later with individual notices and exceptions'),
        ],
        scope='Compiled input inventory and retained notices, not a per-function post-LTO bill of materials. '
              'Shared system libraries and build tools are not bundled in this package.',
        selection='MIT alternatives for active local crates and core; retain compiler_builtins conjunction '
                  'and the core Unicode data exception. See docs/DISTRIBUTION_LICENSES.md.',
    ), indent=2) + '\n')


if __name__ == '__main__':
    main()
