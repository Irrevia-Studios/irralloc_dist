#!/usr/bin/env python3
"""Forbid unsafe code in the active software ChaCha/division implementation."""
import os
import sys
import json
from pathlib import Path
from hardening import host_rust_flags
from rust_lint_policy import with_owned_rust_lints

command = sys.argv[1:]
if any(argument.startswith("@") for argument in command[1:]):
    raise SystemExit("Compiler policy requires explicit arguments; response files are unsupported")


def crate_name(arguments):
    for index, argument in enumerate(arguments):
        if argument.startswith("--crate-name="):
            return argument.split("=", 1)[1]
        if argument == "--crate-name" and index + 1 < len(arguments):
            return arguments[index + 1]
    return None


def target_cfi(arguments):
    selected = ""
    for index, argument in enumerate(arguments):
        if argument == "-Z" and index + 1 < len(arguments):
            argument = "-Z" + arguments[index + 1]
        if argument.startswith("-Zsanitizer="):
            selected = argument.split("=", 1)[1]
    return "cfi" in selected.split(",")


crate = crate_name(command)
if crate is not None and not target_cfi(command):
    # This covers build scripts, std oracles, and direct developer Cargo builds.
    # Target allocator crates already receive the stronger combined-LTO profile.
    command += host_rust_flags(os.environ)
    os.environ.setdefault("RUSTC_BOOTSTRAP", "1")
safe_crates = {"chacha20", "strength_reduce", "rand_core", "cfg_if", "irralloc_siphash"}
unsafe_owned_crates = {"irralloc_rust", "irralloc_allocator"}
root = Path(__file__).resolve().parent
safe_owned_sources = {root / "build.rs", root / "rust/irralloc-allocator/build.rs"}
owned_build_script = any(
    not argument.startswith("-") and Path(argument).resolve() in safe_owned_sources
    for argument in command[1:]
)
if crate in safe_crates | unsafe_owned_crates or owned_build_script:
    # A lint cap or force-warn can weaken even source-level `deny` and `forbid`.
    checked = []
    skip = False
    for argument in command:
        if skip:
            skip = False
        elif argument in ("--cap-lints", "--force-warn"):
            skip = True
        elif not argument.startswith(("--cap-lints=", "--force-warn=")):
            checked.append(argument)
    command = checked
if crate in safe_crates or owned_build_script:
    command.append("--forbid=unsafe_code")
elif crate in unsafe_owned_crates:
    command.append("--deny=unsafe_op_in_unsafe_fn")
command = with_owned_rust_lints(command)
if path := os.environ.get("IRRALLOC_RUST_INVOCATION_LOG"):
    with open(path, "a") as log:
        log.write(json.dumps(command) + "\n")
os.execvp(command[0], command)
