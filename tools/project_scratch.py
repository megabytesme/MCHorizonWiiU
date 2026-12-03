#!/usr/bin/env python3
"""Linux-only disposable scratch leases and read-only inventory; never deletes.

Provision a new root explicitly. Builders may use leased_job() as a context
manager and must keep that context alive until every child process has exited.
run_leased() passes the lease to a direct child across exec. Descendants must
explicitly retain that descriptor if their process launcher closes descriptors;
this is not a guarantee for uncooperative processes and is not deletion proof.
Nothing here adopts existing directories or schedules retention.
"""
import argparse
from contextlib import contextmanager
try:
    import fcntl
except ImportError:
    fcntl = None
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import uuid

ROOT_MARKER = b'{"kind":"mchorizonwiiu-scratch-root","schema":1}\n'
JOB_MARKER = b'{"kind":"mchorizonwiiu-disposable-job","schema":1}\n'
DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE = os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC


def linux_only():
    if not sys.platform.startswith("linux") or fcntl is None:
        raise RuntimeError("project scratch requires Linux flock and directory descriptors")


def open_directory(path):
    """Walk absolute components without following a symlink at any level."""
    path = Path(path)
    if not path.is_absolute() or '..' in path.parts:
        raise ValueError("scratch path must be absolute and contain no parent traversal")
    fd = os.open('/', DIRECTORY)
    try:
        for component in path.parts[1:]:
            child = os.open(component, DIRECTORY, dir_fd=fd)
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def read_exact_file(parent, name, expected):
    fd = os.open(name, FILE, dir_fd=parent)
    try:
        details = os.fstat(fd)
        if not stat.S_ISREG(details.st_mode) or details.st_uid != os.geteuid() or details.st_nlink != 1:
            raise ValueError(f"invalid marker or lock: {name}")
        if expected is not None and os.read(fd, len(expected) + 1) != expected:
            raise ValueError(f"invalid marker: {name}")
        return fd
    except BaseException:
        os.close(fd)
        raise


def create_file(parent, name, content):
    fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600, dir_fd=parent)
    try:
        with os.fdopen(fd, 'wb') as out:
            out.write(content)
            out.flush()
            os.fsync(out.fileno())
    except BaseException:
        raise


def provision(root):
    linux_only()
    root = Path(root)
    if not root.is_absolute() or root.name in ('', '.', '..'):
        raise ValueError("supply an absolute new scratch root")
    parent = open_directory(root.parent)
    try:
        # A repository, including one containing a .git file, is not scratch.
        check = subprocess.run(['git', '-C', str(root.parent), 'rev-parse', '--is-inside-work-tree'],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5, check=False)
        if check.returncode == 0:
            raise ValueError("scratch root must be outside Git checkouts")
        os.mkdir(root.name, 0o700, dir_fd=parent)  # EEXIST is intentional: never adopt.
        fd = os.open(root.name, DIRECTORY, dir_fd=parent)
        try:
            create_file(fd, '.root.lock', b'')
            os.mkdir('locks', 0o700, dir_fd=fd)
            create_file(fd, '.scratch-root', ROOT_MARKER)  # Mark only after setup succeeds.
        finally:
            os.close(fd)
    finally:
        os.close(parent)


def open_root(root):
    linux_only()
    fd = open_directory(root)
    try:
        info = os.fstat(fd)
        if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) & 0o077:
            raise ValueError("scratch root must be owned by this user and private")
        marker = read_exact_file(fd, '.scratch-root', ROOT_MARKER)
        os.close(marker)
        return fd
    except BaseException:
        os.close(fd)
        raise


@contextmanager
def root_lock(root_fd, exclusive):
    fd = read_exact_file(root_fd, '.root.lock', None)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX if exclusive else fcntl.LOCK_SH)
        yield
    finally:
        os.close(fd)


@contextmanager
def _leased_job(root):
    """Yield a job directory and its locked file descriptor."""
    root_fd = open_root(root)
    lease = None
    try:
        with root_lock(root_fd, True):
            locks = os.open('locks', DIRECTORY, dir_fd=root_fd)
            try:
                name = uuid.uuid4().hex
                lease = os.open(name, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600, dir_fd=locks)
                fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
                os.mkdir(name, 0o700, dir_fd=root_fd)
                job = os.open(name, DIRECTORY, dir_fd=root_fd)
                try:
                    create_file(job, '.scratch-job', JOB_MARKER)
                finally:
                    os.close(job)
            finally:
                os.close(locks)
        yield Path(root) / name, lease
    finally:
        if lease is not None:
            os.close(lease)
        os.close(root_fd)


@contextmanager
def leased_job(root):
    """Create a job; keep this context alive until all job children exit."""
    with _leased_job(root) as (path, _lease):
        yield path


def run_leased(root, command, *, timeout):
    """Run a child in a new scratch directory for at most timeout seconds.

    The child receives HORIZON_WIIU_SCRATCH_LEASE_FD and the locked file
    descriptor across exec. Cooperative descendants must explicitly pass it on
    when using APIs such as Python subprocess, which close descriptors by
    default. Never treat this mechanism as proof that arbitrary descendants
    have exited; a child can close or unlock its descriptor. A timeout kills
    the direct child, not independent descendants holding the lease.
    """
    if not command or not isinstance(timeout, (int, float)) or isinstance(timeout, bool) or not 0 < timeout <= 86400:
        raise ValueError("a command and timeout between 0 and 86400 seconds are required")
    with _leased_job(root) as (path, lease):
        env = os.environ.copy()
        env["HORIZON_WIIU_SCRATCH_LEASE_FD"] = str(lease)
        result = subprocess.run(command, cwd=path, env=env, pass_fds=(lease,), timeout=timeout, check=False)
        return path, result.returncode


def inventory(root):
    """List recognized jobs and exclusions without changing filesystem state."""
    root_fd = open_root(root)
    try:
        with root_lock(root_fd, False):
            locks = os.open('locks', DIRECTORY, dir_fd=root_fd)
            try:
                records = []
                for name in sorted(os.listdir(root_fd)):
                    if name in ('.scratch-root', '.root.lock', 'locks'):
                        continue
                    record = {'name': name, 'status': 'excluded'}
                    try:
                        if len(name) != 32 or uuid.UUID(hex=name).hex != name:
                            raise ValueError('not a job identifier')
                        job = os.open(name, DIRECTORY, dir_fd=root_fd)
                        try:
                            marker = read_exact_file(job, '.scratch-job', JOB_MARKER)
                            os.close(marker)
                        finally:
                            os.close(job)
                        lock = read_exact_file(locks, name, None)
                        try:
                            try:
                                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                                record['status'] = 'unleased'
                            except BlockingIOError:
                                record['status'] = 'active'
                        finally:
                            os.close(lock)
                    except (OSError, ValueError) as error:
                        record['reason'] = str(error)
                    records.append(record)
                return records
            finally:
                os.close(locks)
    finally:
        os.close(root_fd)


def audit_job(root, name, *, max_entries=10000, max_depth=32):
    """Inspect one job without following links; never authorize deletion.

    The scan is bounded and may race with writers. Size totals cover regular
    file entries only, include the marker, and count each hardlink separately;
    they are not estimates of reclaimable space. Incomplete scans are partial.
    A lease becoming available does not prove that processes which discarded it
    have exited.
    """
    if not isinstance(name, str) or len(name) != 32 or uuid.UUID(hex=name).hex != name:
        raise ValueError("invalid job identifier")
    if (not isinstance(max_entries, int) or isinstance(max_entries, bool)
            or not 1 <= max_entries <= 100000 or not isinstance(max_depth, int)
            or isinstance(max_depth, bool) or not 0 <= max_depth <= 128):
        raise ValueError("invalid audit bounds")
    root_fd = open_root(root)
    try:
        with root_lock(root_fd, True):
            locks = os.open('locks', DIRECTORY, dir_fd=root_fd)
            try:
                lock = read_exact_file(locks, name, None)
            finally:
                os.close(locks)
            try:
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    lease = 'unleased'
                except BlockingIOError:
                    lease = 'active'
                job = os.open(name, DIRECTORY, dir_fd=root_fd)
                try:
                    marker = read_exact_file(job, '.scratch-job', JOB_MARKER)
                    os.close(marker)
                    device = os.fstat(job).st_dev
                    result = {'name': name, 'lease': lease, 'entries': 0,
                              'directories': 0, 'symlinks': 0, 'regular_files': 0,
                              'special_files': 0, 'hardlinked_files': 0,
                              'logical_bytes': 0, 'allocated_bytes': 0,
                              'complete': True, 'issues': [],
                              'deletion_authorized': False,
                              'reason': 'lease cannot prove all descendants have exited'}
                    def scan(directory, depth):
                        with os.scandir(directory) as entries:
                            for entry in entries:
                                if result['entries'] >= max_entries:
                                    result['complete'] = False
                                    result['issues'].append('entry limit reached')
                                    return False
                                result['entries'] += 1
                                try:
                                    info = entry.stat(follow_symlinks=False)
                                    if stat.S_ISLNK(info.st_mode):
                                        result['symlinks'] += 1
                                    elif stat.S_ISREG(info.st_mode):
                                        result['regular_files'] += 1
                                        result['logical_bytes'] += info.st_size
                                        result['allocated_bytes'] += info.st_blocks * 512
                                        if info.st_nlink > 1:
                                            result['hardlinked_files'] += 1
                                    elif stat.S_ISDIR(info.st_mode):
                                        result['directories'] += 1
                                        if info.st_dev != device:
                                            result['complete'] = False
                                            result['issues'].append('filesystem boundary excluded')
                                        elif depth >= max_depth:
                                            result['complete'] = False
                                            result['issues'].append('depth limit reached')
                                        else:
                                            child = os.open(entry.name, DIRECTORY, dir_fd=directory)
                                            try:
                                                opened = os.fstat(child)
                                                if (opened.st_dev, opened.st_ino) != (info.st_dev, info.st_ino):
                                                    raise OSError('directory changed during audit')
                                                if not scan(child, depth + 1):
                                                    return False
                                            finally:
                                                os.close(child)
                                    else:
                                        result['special_files'] += 1
                                except OSError:
                                    result['complete'] = False
                                    result['issues'].append('entry inaccessible or changed')
                        return True
                    scan(job, 0)
                    return result
                finally:
                    os.close(job)
            finally:
                os.close(lock)
    finally:
        os.close(root_fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('operation', choices=('provision', 'inventory', 'audit'))
    parser.add_argument('root', type=Path)
    parser.add_argument('--job', help='job identifier for bounded read-only audit')
    args = parser.parse_args()
    try:
        if args.operation == 'provision':
            provision(args.root)
        elif args.operation == 'inventory':
            print(json.dumps(inventory(args.root), indent=2))
        else:
            print(json.dumps(audit_job(args.root, args.job), indent=2))
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"scratch: {error}", file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
