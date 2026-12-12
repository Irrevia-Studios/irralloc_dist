"""Shared host compiler settings and result checks for sanitizer fixtures."""

import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
TARGET = 'x86_64-unknown-linux-gnu'


def rust_flags(llvm, sanitizer):
    return [
        '-Zsanitizer=' + sanitizer, '-Zexternal-clangrt',
        '-Copt-level=1', '-Cdebuginfo=2', '-Cforce-frame-pointers=yes',
        '-Cdebug-assertions=yes', '-Coverflow-checks=yes',
        '-Clinker=' + str(llvm / 'clang'), '-Clink-arg=--ld-path=' + str(llvm / 'ld.lld'),
        '-Clink-arg=-fsanitize=' + sanitizer,
    ]


def fixture_environment(rust, llvm):
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(('CONFIG_', 'ASAN_', 'LSAN_', 'TSAN_', 'CARGO_BUILD_'))
           and key not in ('LD_PRELOAD', 'RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER')}
    env.update(
        CARGO_NET_OFFLINE='true', CARGO_INCREMENTAL='0', RUSTC_BOOTSTRAP='1',
        PATH=os.pathsep.join((str(llvm), str(rust), env.get('PATH', ''))),
        RUSTC=str(rust / 'rustc'), RUSTC_WRAPPER='',
    )
    return env


def run_fixture(binary, env, *arguments, expected=0, diagnostics=()):
    result = subprocess.run([binary, *arguments], cwd=ROOT, env=env,
                            capture_output=True, timeout=180)
    label = ' '.join((binary.name, *arguments))
    combined = result.stdout + result.stderr
    if result.returncode != expected or any(message not in combined for message in diagnostics):
        sys.stderr.buffer.write(combined)
        wanted = ', '.join(message.decode() for message in diagnostics)
        raise SystemExit(f'{label} exited with {result.returncode}, expected {expected}'
                         + (f' with {wanted}' if wanted else ''))
    print(f'PASS {label}', flush=True)
