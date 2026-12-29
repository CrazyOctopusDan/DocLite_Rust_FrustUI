"""Compare the PR's old and proposed open_path implementations on real files."""
from pathlib import Path
import os
import subprocess
import sys

old = 'cf98e030f93aff7d44e0fe0ec1940d65f3c39f73'
proposed = 'fd793205559bb42035aff828e97a5b9698562831'
app = Path('frust_app/src/app.rs')
workflows = Path(__file__).parent
candidate = sys.argv[1] == 'candidate'
index = str(Path.cwd() / '.git' / 'candidate-index')
env = dict(os.environ, GIT_INDEX_FILE=index)


def git(*args, data=None):
    return subprocess.check_output(['git', *args], input=data, env=env).decode().strip()


git('read-tree', old)
if candidate:
    patch = (workflows / 'alias.patch').read_bytes().replace(b'\r\n', b'\n')
    git('apply', '--cached', '--unidiff-zero', '-', data=patch)
tree = git('write-tree')
assert tree == (proposed if candidate else git('rev-parse', old + '^{tree}')), tree
assert git('diff', '--name-only', '8df89e55481f062a47bc0df9e105ccf1b50ea1c9', tree) == app.as_posix()
git('checkout-index', '-f', '--', app.as_posix())
git('diff', '--exit-code', '--', 'frust_app/src', 'vendor')
print('candidate=', candidate, 'tree=', tree, 'app.rs=', git('rev-parse', tree + ':' + app.as_posix()), flush=True)
original = app.read_bytes()
extra = (workflows / 'alias-regression.rs').read_text(encoding='utf-8')
try:
    app.write_bytes(original + b'\n' + extra.replace('IS_PROPOSED', str(candidate).lower()).encode())
    subprocess.run(['cargo', '+nightly', 'test', '--locked', 'alias_regression::', '--', '--nocapture'], cwd='frust_app', check=True)
finally:
    app.write_bytes(original)
git('diff', '--exit-code', '--', 'frust_app/src', 'vendor')
