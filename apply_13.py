#!/usr/bin/env python3
from pathlib import Path
import hashlib,json,subprocess,sys
bundle=Path(__file__).resolve().parent;root=Path(subprocess.check_output(['git','rev-parse','--show-toplevel'],text=True).strip());m=json.loads((bundle/'文件校验13.json').read_text());p=bundle/'charge-state-061-13.patch'
def sha(path):
 if path.is_symlink():raise SystemExit('Symlink refused')
 return hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None
if sha(p)!=m['patch_sha256']:sys.exit('Patch SHA mismatch')
if subprocess.check_output(['git','-C',str(root),'branch','--show-current'],text=True).strip()!=m['branch']:sys.exit('Wrong branch')
if subprocess.check_output(['git','-C',str(root),'status','--porcelain','--untracked-files=no'],text=True).strip():sys.exit('Tracked worktree not clean')
for x in m['files']:
 q=root/x['path']
 if sha(q)!=x['before']:sys.exit('Baseline mismatch: '+x['path'])
subprocess.run(['git','-C',str(root),'apply','--check',str(p)],check=True);subprocess.run(['git','-C',str(root),'apply',str(p)],check=True)
for x in m['files']:
 if sha(root/x['path'])!=x['after']:sys.exit('After SHA mismatch: '+x['path'])
print('13 applied; charge status distinguishes normal/fast/unknown. No active charging control.')