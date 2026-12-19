#!/usr/bin/env python3
"""Apply only to the verified Skyward 0.6.1 dada baseline. Does not commit/push."""
from pathlib import Path
import hashlib
import json
import subprocess
import sys

bundle = Path(__file__).resolve().parent
root = Path(subprocess.check_output(['git', 'rev-parse', '--show-toplevel'], text=True).strip())
def run(*args):
    return subprocess.check_output(['git', '-C', str(root), *args], text=True).strip()
def digest(path):
    if path.is_symlink():
        raise SystemExit(f'Symlink refused: {path}')
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None
manifest = json.loads((bundle / '文件校验.json').read_text())
patch = bundle / 'dada-0.6.1-dada.2-apps-fullback.patch'
if digest(patch) != manifest['patch_sha256']:
    sys.exit('Patch checksum mismatch; stopped.')
if run('branch', '--show-current') != manifest['branch']:
    sys.exit('Wrong branch; stopped.')
if run('status', '--porcelain', '--untracked-files=no'):
    sys.exit('Tracked files have uncommitted changes; stopped.')
paths = []
for entry in manifest['files']:
    path = root / entry['path']
    if not path.resolve().is_relative_to(root.resolve()):
        sys.exit('Unsafe path; stopped.')
    if entry['before'] is None and path.exists():
        sys.exit(f'New file already exists: {entry["path"]}')
    if digest(path) != entry['before']:
        sys.exit(f'Baseline mismatch: {entry["path"]}; no files changed.')
    paths.append(entry['path'])
subprocess.run(['git', '-C', str(root), 'apply', '--check', str(patch)], check=True)
subprocess.run(['git', '-C', str(root), 'apply', str(patch)], check=True)
for entry in manifest['files']:
    if digest(root / entry['path']) != entry['after']:
        sys.exit(f'After checksum mismatch: {entry["path"]}; do not commit.')
print('Merged 0.6.1-dada.2 applied. All after checksums matched. No commit or push performed.')
print('Stage only these source files:')
for path in paths:
    print(path)
