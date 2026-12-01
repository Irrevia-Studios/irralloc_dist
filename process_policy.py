"""Shared build deadlines and decoding of captured timeout output."""
import math
import errno
from pathlib import Path
import resource


def decoded_output(value):
    return value.decode('utf-8', errors='replace') if isinstance(value, bytes) else value or ''


def build_timeout(env):
    """Allow slow builders a configurable positive deadline, in seconds."""
    try:
        value = float(env.get('IRRALLOC_BUILD_TIMEOUT', '1800'))
    except ValueError as error:
        raise SystemExit('IRRALLOC_BUILD_TIMEOUT must be a positive finite number of seconds') from error
    if not math.isfinite(value) or value <= 0:
        raise SystemExit('IRRALLOC_BUILD_TIMEOUT must be a positive finite number of seconds')
    return value


def limit_core_dumps():
    """Exclude fixture memory from file and piped core dumps."""
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    # Linux ignores RLIMIT_CORE for a piped collector. This mask survives exec
    # and excludes the allocator's large mappings from any collected dump.
    try:
        Path('/proc/self/coredump_filter').write_text('0\n')
        observed = Path('/proc/self/coredump_filter').read_text().strip()
    except OSError as error:
        if error.errno not in (errno.ENOENT, errno.EACCES, errno.EPERM, errno.EROFS):
            raise
        # Some kernels and restricted/read-only proc mounts omit this control.
        print('Core dumps: limit=0; coredump_filter unavailable', flush=True)
        return
    if int(observed, 16) != 0:
        raise SystemExit('Unable to exclude native fixture memory from core dumps')
    try:
        pattern = Path('/proc/sys/kernel/core_pattern').read_text().strip()
    except OSError as error:
        if error.errno not in (errno.ENOENT, errno.EACCES, errno.EPERM, errno.EROFS):
            raise
        pattern = 'unavailable'
    print('Core dumps: limit=0; filter=0; host pattern=' + pattern, flush=True)
