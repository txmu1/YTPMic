import json, os, subprocess, sys
# Тексты лицензий всех библиотек, попавших в exe (цель x86_64-pc-windows-gnu), + шрифты Fira Sans (OFL).
# Claude Developer, 19.12.2026
app, out = sys.argv[1], sys.argv[2]
env = dict(os.environ)
meta = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu'],
                                 cwd=app, capture_output=True, text=True, env=env, check=True).stdout)
pk = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
root = meta['resolve']['root']
# только обычные зависимости (без dev и build), достижимые от программы
seen, stack = set(), [root]
while stack:
    i = stack.pop()
    if i in seen:
        continue
    seen.add(i)
    for d in nodes[i]['deps']:
        if any(k.get('kind') in (None, 'normal') for k in d['dep_kinds']):
            stack.append(d['pkg'])
seen.discard(root)
names = sorted(seen, key=lambda i: (pk[i]['name'], pk[i]['version']))
parts = ['YTP Mic 2 — лицензии сторонних компонентов\n',
         'Программа собрана из библиотек с открытым кодом. Ниже — каждая библиотека, её лицензия и текст лицензии из её исходников.\n']
missing = []
texts = {}
apache_full = None
for i in names:
    p = pk[i]
    d = os.path.dirname(p['manifest_path'])
    files = sorted(f for f in os.listdir(d) if f.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE')) and os.path.isfile(os.path.join(d, f)))
    fdir = os.path.join(d, 'fonts')
    if os.path.isdir(fdir):
        files += sorted(os.path.join('fonts', f) for f in os.listdir(fdir) if f.lower().endswith('.txt'))
    parts.append('=' * 78 + '\n%s %s — %s\n' % (p['name'], p['version'], p.get('license') or 'см. файл лицензии'))
    if p.get('repository'):
        parts.append('Источник: %s\n' % p['repository'])
    if not files:
        missing.append('%s %s (%s)' % (p['name'], p['version'], p.get('license')))
        lic = p.get('license') or ''
        if 'Apache-2.0' in lic:
            parts.append('Файла лицензии в пакете нет. Используется на условиях Apache License 2.0 (%s); полный текст — '
                         'в разделе «APACHE LICENSE 2.0» в конце этого файла.\n' % lic)
        else:
            parts.append('(файла лицензии в пакете нет; лицензия по описанию пакета: %s)\n' % lic)
    for f in files:
        t = open(os.path.join(d, f), encoding='utf-8', errors='replace').read().strip()
        if apache_full is None and 'Apache License' in t and 'Version 2.0' in t and 'TERMS AND CONDITIONS' in t:
            apache_full = t
        key = t[:4000]
        if key in texts:
            parts.append('[%s — текст совпадает с лицензией %s выше]\n' % (f, texts[key]))
        else:
            texts[key] = '%s %s/%s' % (p['name'], p['version'], f)
            parts.append('--- %s ---\n%s\n' % (f, t))
if apache_full:
    parts.append('=' * 78 + '\nAPACHE LICENSE 2.0 (полный текст для пакетов выше, где написано «на условиях Apache License 2.0»)\n' + apache_full + '\n')
else:
    print('ВНИМАНИЕ: полного текста Apache-2.0 среди пакетов не нашлось')
fonts = os.path.join(app, 'assets', 'fonts', 'OFL.txt')
parts.append('=' * 78 + '\nШрифты Fira Sans и Fira Sans Extra Condensed — SIL Open Font License 1.1\nИсточник: https://github.com/google/fonts/tree/main/ofl/firasans\n--- OFL.txt ---\n' + open(fonts, encoding='utf-8').read().strip() + '\n')
open(out, 'w', encoding='utf-8', newline='\r\n').write('\n'.join(parts))
print('библиотек', len(names), 'без файла лицензии', len(missing))
for m in missing:
    print('  ', m)
