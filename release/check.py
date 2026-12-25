"""Fails if a program holds a path of the computer it was built on, or needs a library that Windows does not bring along."""
import re, struct, sys

BAD = re.compile(rb'(?i)[a-z]:[\\/]+users[\\/]+[\x20-\x7e]{1,80}|/c/users/[\x20-\x7e]{1,80}|[a-z]:[\\/]+[\x20-\x7e]{0,60}(?:\.cargo|go[\\/]pkg)[\x20-\x7e]{0,60}')
WINDOWS = re.compile(r'(?i)(kernel32|kernelbase|user32|gdi32|advapi32|shell32|ole32|oleaut32|ntdll|opengl32|ws2_32|bcrypt|bcryptprimitives|imm32|dwmapi|uxtheme|propsys|comctl32|comdlg32|shlwapi|avrt|winmm|psapi|combase|mmdevapi|dxgi|version|setupapi|userenv|api-ms-win-core-[\w-]+)\.(dll|drv)$')


def needs(b):
    """The names in the import table."""
    pe = struct.unpack_from('<I', b, 60)[0]
    count, size = struct.unpack_from('<H', b, pe + 6)[0], struct.unpack_from('<H', b, pe + 20)[0]
    parts = [struct.unpack_from('<8sIIII', b, pe + 24 + size + 40 * i) for i in range(count)]
    at = lambda rva: next((rva - s[2] + s[4] for s in parts if s[2] <= rva < s[2] + max(s[1], s[3])), None)
    wide = struct.unpack_from('<H', b, pe + 24)[0] == 0x20B
    o, names = at(struct.unpack_from('<I', b, pe + 24 + (112 if wide else 96) + 8)[0]), []
    while o and struct.unpack_from('<I', b, o + 12)[0]:
        p = at(struct.unpack_from('<I', b, o + 12)[0])
        names.append(b[p:b.index(b'\0', p)].decode())
        o += 20
    return names


wrong = False
for f in sys.argv[1:]:
    b = open(f, 'rb').read()
    paths, odd = sorted({m.group().decode('latin1') for m in BAD.finditer(b)}), [n for n in needs(b) if not WINDOWS.match(n)]
    print(f'{f.replace(chr(92), "/").split("/")[-1]}: {len(b) / 1e6:.1f} MB, paths of this computer: {len(paths)}, needs besides Windows: {odd or "nothing"}')
    for p in paths[:5]: print('   ', p)
    wrong |= bool(paths or odd)
sys.exit(wrong)
