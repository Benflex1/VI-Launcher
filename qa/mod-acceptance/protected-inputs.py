#!/usr/bin/env python3
"""Prints the protected runtime inputs of the CNF v1.2.4-amd mod contract.

Usage: protected-inputs.py <installation root>

Reproduces VI Launcher's digests so a reviewer can check the values pinned
in `src-tauri/src/mod_contract.rs` (`cnf_v124_protected_inputs`) against an
installation independently:

- a file: SHA-256 of its bytes (`adapters::hash_file`);
- a tree: `adapters::shader_digest`, the file count and a SHA-256 over every
  regular file's relative path, size and bytes in byte order of the path.
  Links and special files are refused, as in the launcher.

The executable is not listed: the contract pins it as `binary_hash`.
"""
import hashlib
import os
import stat
import struct
import sys

# Every runtime-local input the modded wrapper binds into the sandbox,
# relative to the installation root, in the contract's order.
INPUTS = [
    ("tree", "cnf-eval/runtime/app-cnf-v124/shader-replace"),
    ("file", "victory-xmem-runtime-97c995c/app/d3d12.dll"),
    ("file", "victory-xmem-runtime-97c995c/app/d3d12core.dll"),
    ("file", "victory-xmem-runtime-97c995c/app/dxgi.dll"),
    ("file", "victory-xmem-runtime-97c995c/app/d3dcompiler_47.dll"),
    ("tree", "victory-xmem-runtime-97c995c/app/dxc"),
    ("tree", "victory-xmem-build-97c995c/deps/mesa-inst"),
    ("file", "victory-amd/fidelityfx/amd_fidelityfx_loader_dx12.dll"),
    ("file", "victory-amd/fidelityfx/amd_fidelityfx_upscaler_dx12.dll"),
    ("file", "victory-amd/fidelityfx/amd_fidelityfx_framegeneration_dx12.dll"),
]


def no_links(root, relative):
    path = root
    for part in relative.split("/"):
        path = os.path.join(path, part)
        if os.path.islink(path):
            sys.exit(f"refused: {relative} passes through a link")
    return path


def file_digest(path):
    if not stat.S_ISREG(os.lstat(path).st_mode):
        sys.exit(f"refused: {path} is not a regular file")
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()


def tree_digest(root):
    files = []

    def collect(directory, depth):
        if depth > 4:
            sys.exit(f"refused: {directory} is nested too deeply")
        for name in os.listdir(directory):
            path = os.path.join(directory, name)
            mode = os.lstat(path).st_mode
            if stat.S_ISDIR(mode):
                collect(path, depth + 1)
            elif stat.S_ISREG(mode):
                files.append(os.fsencode(os.path.relpath(path, root)))
            else:
                sys.exit(f"refused: {path} is a link or special file")

    collect(root, 0)
    files.sort()
    sha = hashlib.sha256()
    for relative in files:
        with open(os.path.join(os.fsencode(root), relative), "rb") as handle:
            data = handle.read()
        sha.update(struct.pack("<Q", len(relative)) + relative)
        sha.update(struct.pack("<Q", len(data)) + data)
    return len(files), sha.hexdigest()


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    root = os.path.realpath(sys.argv[1])
    for kind, relative in INPUTS:
        path = no_links(root, relative)
        if kind == "file":
            print(f"file  {relative}  1  {file_digest(path)}")
        else:
            count, digest = tree_digest(path)
            print(f"tree  {relative}  {count}  {digest}")


if __name__ == "__main__":
    main()
