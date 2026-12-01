#!/usr/bin/env python3
"""Check crash policy inheritance and signal status with sparse large mappings."""
import os
import errno
import io
from pathlib import Path
import signal
import subprocess
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
import process_policy


class CrashPolicy(unittest.TestCase):
    def test_restricted_proc_retains_the_zero_limit(self):
        for number in (errno.ENOENT, errno.EACCES, errno.EPERM, errno.EROFS):
            with (self.subTest(errno=number),
                  patch.object(process_policy.resource, 'setrlimit') as limit,
                  patch.object(Path, 'write_text', side_effect=OSError(number, 'restricted proc')),
                  patch('sys.stdout', new_callable=io.StringIO) as output):
                process_policy.limit_core_dumps()
                limit.assert_called_once_with(process_policy.resource.RLIMIT_CORE, (0, 0))
                self.assertIn('coredump_filter unavailable', output.getvalue())

    def test_incorrect_filter_and_unexpected_io_fail_closed(self):
        with (patch.object(process_policy.resource, 'setrlimit'),
              patch.object(Path, 'write_text'), patch.object(Path, 'read_text', return_value='1')):
            with self.assertRaisesRegex(SystemExit, 'Unable to exclude'):
                process_policy.limit_core_dumps()
        with (patch.object(process_policy.resource, 'setrlimit'),
              patch.object(Path, 'write_text', side_effect=OSError(errno.EIO, 'device error'))):
            with self.assertRaises(OSError):
                process_policy.limit_core_dumps()

    def child(self, source):
        return subprocess.run([sys.executable, '-c', source], cwd=ROOT,
                              env=os.environ.copy(), capture_output=True,
                              text=True, timeout=15)

    @unittest.skipUnless(Path('/proc/self/coredump_filter').exists(),
                         'Kernel does not expose coredump_filter')
    def test_filter_survives_exec(self):
        result = self.child('''
import subprocess, sys
from process_policy import limit_core_dumps
limit_core_dumps()
subprocess.run([sys.executable, '-c', ''' + repr('''
from pathlib import Path
import resource
assert resource.getrlimit(resource.RLIMIT_CORE) == (0, 0)
assert int(Path('/proc/self/coredump_filter').read_text(), 16) == 0
''') + '''], check=True)
''')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_sparse_mapping_crash_retains_signal(self):
        result = self.child('''
import mmap, os, signal
from process_policy import limit_core_dumps
limit_core_dumps()
# Reserve a terabyte without committing it, as allocator fixtures do.
mapping = mmap.mmap(-1, 1 << 40,
                    flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS | 0x4000,
                    prot=mmap.PROT_READ | mmap.PROT_WRITE)
mapping[0] = 1
os.kill(os.getpid(), signal.SIGILL)
''')
        self.assertEqual(result.returncode, -signal.SIGILL,
                         result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
