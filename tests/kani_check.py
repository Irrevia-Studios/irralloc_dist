#!/usr/bin/env python3
"""Run the routine Kani proof corpus and its tested configuration variants."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from rust_lint_policy import RUST_LINT_FLAGS

PROOFS = ROOT / 'tests/kani'
# Kani injects a macro-use extern crate ahead of every harness.
KANI_LINT_FLAGS = tuple(flag for flag in RUST_LINT_FLAGS if flag != '--warn=macro-use-extern-crate')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--driver', default='kani')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True)
    env = {**os.environ, 'CARGO_NET_OFFLINE': 'true'}
    env.pop('CARGO_ENCODED_RUSTFLAGS', None)
    subprocess.run([args.driver, '--version'], cwd=ROOT, env=env, check=True, timeout=30)

    def proof(name, *, source=None, solver='kissat', edition='2024', flags=(), options=()):
        command = [args.driver, '--solver', solver, '--target-dir', str(output / name),
                   str(PROOFS / ((source or name) + '.rs')), *options]
        proof_env = {**env, 'RUSTFLAGS': ' '.join(('--edition=' + edition, *flags, *KANI_LINT_FLAGS))}
        print('CHECK Kani ' + name, flush=True)
        subprocess.run(command, cwd=ROOT, env=proof_env, check=True, timeout=1200)

    for name in ('slot_bitmap', 'reference_state', 'memory', 'canary_cache',
                 'access_policy', 'runtime', 'fork_state', 'padding'):
        proof(name)
    for name in ('extended', 'compact_geometry', 'page_sized_large'):
        flags = ('--check-cfg=cfg(compact_geometry)', '--check-cfg=cfg(page_sized_large)')
        if name != 'extended':
            flags += ('--cfg=' + name,)
        proof(name, source='geometry', flags=flags, options=('-Z', 'stubbing'))
    proof('reciprocal', edition='2015', flags=('--check-cfg=cfg(test)',))
    slab_cfg = '--check-cfg=cfg(slab_canary_layout)'
    proof('bookkeeping', solver='cadical', flags=(slab_cfg,))
    proof('slab-canary-layout', source='bookkeeping', solver='cadical',
          flags=(slab_cfg, '--cfg=slab_canary_layout'), options=('--harness', 'slab_metadata'))
    proof('moving_resize', solver='cadical')
    proof('random', solver='cadical')
    proof('canary', solver='cadical', flags=('--cfg=canary_backend="siphash"',
          '--check-cfg=cfg(canary_backend,values("siphash","chacha","xor"))'))
    proof('type_registry', solver='cadical',
          options=('-Z', 'unstable-options', '--cbmc-args', '--unwindset', 'memcmp.0:36'))


if __name__ == '__main__':
    main()
