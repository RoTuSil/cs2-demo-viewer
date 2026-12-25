"""Writes the licences of everything that is built into the programs, each text once with all it belongs to."""
import json, os, re, subprocess, sys

sys.stdout.reconfigure(encoding='utf8', newline='\n')
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
NAMES = re.compile(r'(?i)^(licen[sc]e|copying|copyright|notice|unlicense|patents)([-._].*)?$')
texts, missing = {}, []


def files(top):
    """Licence files of a package, and of what it carries along from others."""
    for d, below, names in os.walk(top):
        below[:] = sorted(x for x in below if x.lower() not in ('target', 'tests', 'testdata', 'examples', 'benches', '.git', 'node_modules'))
        for n in sorted(names):
            if NAMES.match(n) and os.path.splitext(n)[1].lower() not in ('.rs', '.go', '.html', '.py'): yield os.path.join(d, n)


def add(name, top):
    found = False
    for f in files(top):
        with open(f, encoding='utf8', errors='replace') as h: t = '\n'.join(l.rstrip() for l in h.read().replace('\r', '').strip().split('\n'))
        if len(t) < 60: continue  # a link to a file that was not taken along
        found = True
        inside = os.path.relpath(os.path.dirname(f), top).replace('\\', '/')
        texts.setdefault(t, []).append(name + ('' if inside == '.' else f' ({inside})'))
    return found


def run(*a, cwd): return subprocess.run(a, cwd=os.path.join(ROOT, cwd), capture_output=True, text=True, encoding='utf8', check=True).stdout


for p in sorted(json.loads(run('cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc', cwd='native'))['packages'], key=lambda p: p['name']):
    if p['source'] and not add(f"{p['name']} {p['version']}", os.path.dirname(p['manifest_path'])): missing.append(p)
seen = set()
for l in run('go', 'list', '-deps', '-f', '{{with .Module}}{{if .Version}}{{.Path}}|{{.Version}}|{{.Dir}}{{end}}{{end}}', './cmd/...', cwd='parser').splitlines():
    if l and l not in seen:
        seen.add(l); path, version, top = l.split('|')
        if not add(f'{path} {version}', top): sys.exit(f'{path} has no licence')
goroot = run('go', 'env', 'GOROOT', cwd='parser').strip()
with open(os.path.join(goroot, 'LICENSE'), encoding='utf8') as h: texts.setdefault(h.read().strip(), []).append('The Go runtime and standard library')

MIT = '''Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.'''
apache = next(t for t in texts if t.lstrip().startswith('Apache License') and 'END OF TERMS AND CONDITIONS' in t)
boost = next(t for t in texts if 'Boost Software License - Version 1.0' in t)
texts.setdefault(MIT, []).append('The Rust standard library, Copyright (c) The Rust Project Contributors (MIT OR Apache-2.0)')
texts[MIT].append('meshoptimizer (inside meshopt), Copyright (c) Arseny Kapoulkine, https://github.com/zeux/meshoptimizer (MIT)')
for p in missing:
    who = f"{p['name']} {p['version']}, {', '.join(re.sub(r' *<[^>]*>', '', a) for a in p['authors']) or 'its authors'}, {p['repository']} ({p['license']})"
    text = MIT if 'MIT' in p['license'] else apache if 'Apache-2.0' in p['license'] else boost if 'BSL-1.0' in p['license'] else sys.exit(f"{p['name']}: {p['license']}")
    texts[text].append(who)

print('Licences of what is built into the programs of CS2 Demo Viewer. The viewer itself is under the MIT licence, see LICENSE.')
print('symphonia is under the Mozilla Public License 2.0; its unchanged source is at https://github.com/pdeljanov/Symphonia and on https://crates.io.')
for t, who in sorted(texts.items(), key=lambda x: x[1][0].lower()):
    print('\n' + '=' * 100); [print(w) for w in sorted(set(who), key=str.lower)]; print('-' * 100 + '\n\n' + t)
