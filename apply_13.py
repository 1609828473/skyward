import hashlib, json, subprocess
from pathlib import Path

def git(*args):
    return subprocess.check_output(['git', *args], text=True).strip()

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

if git('branch', '--show-current') != 'port/upstream-0.6.1-dada' or git('status', '--porcelain'):
    raise SystemExit('分支不正确或工作区不干净，未应用。')
checks = json.loads(Path('charge-13.json').read_text())
patch = Path('charge-13.patch')
paths = [line[6:] for line in patch.read_text().splitlines() if line.startswith('+++ b/')]
if len(paths) != 7 or paths != list(checks):
    raise SystemExit('补丁路径和校验清单不一致。')
if sha('crates/skyward-info/src/lib.rs') != 'b47f321aa41c5ec1d7d0affdccf4665aa37999186eeb0433f74ee169332c1722':
    raise SystemExit('电池读取基线不符，未应用。')
for path, (before, _) in checks.items():
    if sha(path) != before:
        raise SystemExit(f'应用前校验不符：{path}')
subprocess.run(['git', 'apply', '--check', str(patch)], check=True)
subprocess.run(['git', 'apply', str(patch)], check=True)
for path, (_, after) in checks.items():
    if sha(path) != after:
        raise SystemExit(f'应用后校验不符：{path}；请勿提交。')
print('13号充电显示补丁：7个文件应用和校验通过。')
