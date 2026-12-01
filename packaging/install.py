#!/usr/bin/env python3
"""Stage the public production DSO, development interface and license notices."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build-dir', required=True)
    parser.add_argument('--pkgdir', required=True)
    parser.add_argument('--libdir', default='/usr/lib')
    parser.add_argument('--licensedir', default='/usr/share/licenses/irralloc')
    parser.add_argument('--docdir', default='/usr/share/doc/irralloc')
    parser.add_argument('--system-licenses', choices=['arch', 'fedora', 'debian', 'gentoo'], required=True)
    args = parser.parse_args()
    build = Path(args.build_dir).resolve()
    stage = Path(args.pkgdir).resolve()
    if stage == Path('/'):
        parser.error('--pkgdir must be a staging directory')
    for name in ('libdir', 'licensedir', 'docdir'):
        path = Path(getattr(args, name))
        if not path.is_absolute() or '..' in path.parts:
            parser.error('--' + name + ' must be an absolute package path without parent components')
    complete = json.loads((build / 'build-complete.json').read_text())
    config = json.loads((build / 'configuration.json').read_text())
    tools = json.loads((build / 'toolchain.json').read_text())
    if (not complete['complete'] or complete['lto'] != 'deferred-full'
            or config.get('CONFIG_NATIVE') != 'false'
            or config.get('CONFIG_RUST_UB_CHECKS', 'false') != 'false'
            or config.get('CONFIG_POLLY', 'true') != 'true'
            or tools['cxx_standard_library'] != 'libstdc++'):
        raise SystemExit('Packaging requires a completed baseline-CPU production build with Polly and libstdc++')

    def write(relative, data, mode=0o644):
        destination = stage / relative.lstrip('/')
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
        destination.chmod(mode)

    write(args.libdir + '/libirralloc.so', (build / 'libirralloc.so').read_bytes(), 0o755)
    write('/usr/include/irralloc.h', (ROOT / 'include/irralloc.h').read_bytes())
    metadata = (ROOT / 'packaging/irralloc.pc').read_text().replace(
        'libdir=${prefix}/lib', 'libdir=' + args.libdir)
    write(args.libdir + '/pkgconfig/irralloc.pc', metadata.encode())
    readme = (ROOT / 'packaging/README.package').read_text().replace(
        '@LIBDIR@', args.libdir).replace('@LICENSEDIR@', args.licensedir)
    write(args.docdir + '/README', readme.encode())
    subprocess.run([sys.executable, ROOT / 'packaging/install_licenses.py',
                    '--build-dir', build, '--pkgdir', stage, '--licensedir', args.licensedir,
                    '--system-licenses', args.system_licenses], check=True)


if __name__ == '__main__':
    main()
