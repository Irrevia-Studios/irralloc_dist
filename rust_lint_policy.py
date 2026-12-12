#!/usr/bin/env python3
"""Apply rustc lints to project-owned allocator and fixture sources."""
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent
OWNED_SOURCE_DIRS = (ROOT / 'src', ROOT / 'tests')

# Use stable lints shared by the native and proof compilers. Keep deliberate
# FFI/unsafe code, downlevel verifier editions, explicit ABI paths and
# fixture-specific dependency use under their existing source policies.
RUST_LINTS = (
    'future-incompatible',
    'keyword-idents',
    'let-underscore',
    'nonstandard-style',
    'refining-impl-trait',
    'rust-2018-compatibility',
    'rust-2018-idioms',
    'rust-2021-compatibility',
    'rust-2024-compatibility',
    'unknown-or-malformed-diagnostic-attributes',
    'unused',
    'ambiguous-negative-literals',
    'closure-returning-async-block',
    'deprecated-in-future',
    'deref-into-dyn-supertrait',
    'ffi-unwind-calls',
    'impl-trait-redundant-captures',
    'linker-info',
    'macro-use-extern-crate',
    'meta-variable-misuse',
    'non-ascii-idents',
    'raw-borrows-via-references',
    'redundant-imports',
    'redundant-lifetimes',
    'single-use-lifetimes',
    'trivial-casts',
    'trivial-numeric-casts',
    'unit-bindings',
    'unnameable-types',
    'unused-import-braces',
    'unused-lifetimes',
    'variant-size-differences',
)
RUST_LINT_FLAGS = tuple('--warn=' + lint for lint in RUST_LINTS)


def with_owned_rust_lints(command):
    """Scope policy by the crate root, including standalone rustc invocations."""
    for argument in command[1:]:
        source = str(argument)
        if source.startswith('-') or not source.endswith('.rs'):
            continue
        path = Path(source).resolve()
        if any(path.is_relative_to(directory) for directory in OWNED_SOURCE_DIRS):
            return [*command, *(flag for flag in RUST_LINT_FLAGS if flag not in command)]
    return command


if __name__ == '__main__':
    arguments = with_owned_rust_lints(sys.argv[1:])
    os.execvp(arguments[0], arguments)
