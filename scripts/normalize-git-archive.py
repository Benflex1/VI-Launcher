#!/usr/bin/env python3
"""Normalize a git-archive tar stream for reproducible release tarballs.

`git archive` writes a pax global header containing the commit id and stamps
every entry with the commit time. Both make the archive depend on the packaging
commit itself. This filter keeps the tree content, modes and paths, but fixes
ownership and mtimes and drops commit/time pax metadata.
"""
import sys
import tarfile

try:
    source = tarfile.open(fileobj=sys.stdin.buffer, mode="r|")
except tarfile.ReadError as error:
    sys.exit(f"normalize-git-archive: input is not a tar stream ({error})")
target = tarfile.open(fileobj=sys.stdout.buffer, mode="w|", format=tarfile.PAX_FORMAT)
for member in source:
    member.mtime = 0
    member.uid = 0
    member.gid = 0
    member.uname = "root"
    member.gname = "root"
    member.pax_headers = {
        key: value
        for key, value in member.pax_headers.items()
        if key not in ("mtime", "atime", "ctime", "comment")
    }
    data = source.extractfile(member) if member.isreg() else None
    target.addfile(member, data)
target.close()
