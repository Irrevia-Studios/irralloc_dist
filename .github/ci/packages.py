#!/usr/bin/env python3
"""Build native packages, install them, and test the installed payload."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]


def run(command, **kwargs):
    print('PACKAGE ' + ' '.join(map(str, command)), flush=True)
    return subprocess.run(list(map(str, command)), check=True, **kwargs)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    distro = os.environ['DISTRO']
    if distro not in ('arch', 'fedora', 'debian', 'ubuntu'):
        raise SystemExit('Unsupported package distribution')
    output = ROOT / 'builds/release' / distro
    output.mkdir(parents=True, exist_ok=False)
    version = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
    commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
    with tempfile.TemporaryDirectory(prefix='irralloc-packages-') as temporary:
        work = Path(temporary)
        archive = work / f'irralloc-{version}.tar.gz'
        with archive.open('wb') as stream:
            run(['git', 'archive', '--format=tar.gz', f'--prefix=irralloc-{version}/', 'HEAD'],
                cwd=ROOT, stdout=stream)
        with tarfile.open(archive) as stream:
            stream.extractall(work, filter='data')
        source = work / f'irralloc-{version}'
        env = {**os.environ, 'DEB_BUILD_OPTIONS': 'nocheck', 'DEB_BUILD_PROFILES': 'nocheck'}
        if distro == 'arch':
            home = work / 'cargo-home'
            home.mkdir()
            (home / 'config.toml').write_text('[net]\noffline = true\n[build]\nincremental = false\n')
            env['CARGO_HOME'] = str(home)
            run(['useradd', '--create-home', 'package-builder'])
            run(['chown', '-R', 'package-builder:package-builder', work])
            work.chmod(0o755)
            run(['runuser', '-u', 'package-builder', '--', 'env',
                 'HOME=/home/package-builder', 'PATH=' + env['PATH'],
                 'makepkg', '--cleanbuild', '--nodeps',
                 '--nocheck', '--nosign', '--noconfirm'], cwd=source, env=env)
            packages = sorted(source.glob('irralloc-*.pkg.tar.zst'))
            library, licenses = Path('/usr/lib/libirralloc.so'), Path('/usr/share/licenses/irralloc')
            install = ['pacman', '-U', '--noconfirm']
        elif distro == 'fedora':
            top = work / 'rpm'
            (top / 'SOURCES').mkdir(parents=True)
            shutil.copy2(archive, top / 'SOURCES' / archive.name)
            run(['rpmbuild', '-bb', '--nodeps', '--without', 'tests', '--define',
                 '_topdir ' + str(top), ROOT / 'packaging/fedora/irralloc.spec'], env=env)
            packages = sorted((top / 'RPMS').glob('**/irralloc-*.rpm'))
            library, licenses = Path('/usr/lib64/libirralloc.so'), Path('/usr/share/licenses/irralloc')
            # Fedora 45 requires signatures by default. This job installs its
            # own unsigned RPM after checking the SHA-256 of the copied package.
            install = ['rpm', '-Uvh', '--replacepkgs', '--nosignature']
        else:
            run(['dpkg-buildpackage', '--build=binary', '--no-sign'], cwd=source, env=env)
            packages = sorted(work.glob('irralloc_*.deb'))
            library = Path('/usr/lib/x86_64-linux-gnu/libirralloc.so')
            licenses = Path('/usr/share/doc/irralloc')
            # Official minimal images may exclude /usr/share/doc at unpack time.
            install = ['dpkg', '--path-include=/usr/share/doc/irralloc',
                       '--path-include=/usr/share/doc/irralloc/*', '--install']
        if len(packages) != 1:
            raise SystemExit('Expected exactly one native runtime package: ' + str(packages))
        package = output / ('irralloc-' + distro + '-' + packages[0].name)
        shutil.copy2(packages[0], package)
        checksum = digest(package)
        (output / f'SHA256SUMS-{distro}').write_text(checksum + '  ' + package.name + '\n')
        if digest(package) != checksum:
            raise SystemExit('Package changed before installation')
        if distro in ('debian', 'ubuntu'):
            contents = subprocess.check_output(['dpkg-deb', '--contents', str(package)], text=True)
            if './usr/share/doc/irralloc/installed-notices.json' not in contents:
                raise SystemExit('Debian package is missing its notice inventory')
            for config in sorted(Path('/etc/dpkg/dpkg.cfg.d').glob('*')):
                if config.is_file():
                    for line in config.read_text().splitlines():
                        if line.lstrip().startswith(('path-exclude ', 'path-include ', 'path-exclude=', 'path-include=')):
                            print('DPKG unpack filter: ' + line, flush=True)
        run([*install, package])
        run([sys.executable, ROOT / 'packaging/smoke.py', '--library', library,
             '--licensedir', licenses, '--output', ROOT / 'builds' / ('ci-installed-' + distro)])
        (output / f'provenance-{distro}.json').write_text(json.dumps(dict(
            repository='Irrevia-Studios/irralloc_dist', commit=commit, distro=distro,
            package=package.name, sha256=checksum, installed_library_sha256=digest(library),
            installed_smoke_passed=True,
            package_signing='Unsigned native package; SHA-256 integrity manifest provided.',
            checks='Production/UB distro checks and installed-package smoke; full native matrix runs independently.',
        ), indent=2) + '\n')


if __name__ == '__main__':
    main()
