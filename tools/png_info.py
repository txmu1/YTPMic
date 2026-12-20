import struct, sys, zlib
# Разбор PNG без библиотек: размер, доля непрозрачных пикселей, основные цвета, рамка по альфе. 19.12.2026

def load(path):
    d = open(path, 'rb').read()
    pos, idat, w, h, ct = 8, b'', 0, 0, 6
    while pos < len(d):
        n = struct.unpack('>I', d[pos:pos + 4])[0]
        t = d[pos + 4:pos + 8]
        c = d[pos + 8:pos + 8 + n]
        if t == b'IHDR':
            w, h = struct.unpack('>II', c[:8])
            ct = c[9]
        if t == b'IDAT':
            idat += c
        pos += 12 + n
    bpp = {6: 4, 2: 3}[ct]
    raw = zlib.decompress(idat)
    stride = w * bpp
    out = bytearray()
    prev = bytearray(stride)
    i = 0
    for _ in range(h):
        f = raw[i]
        i += 1
        line = bytearray(raw[i:i + stride])
        i += stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1:
                line[x] = (line[x] + a) % 256
            elif f == 2:
                line[x] = (line[x] + b) % 256
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) % 256
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[x] = (line[x] + pred) % 256
        out += line
        prev = line
    return w, h, bpp, out

w, h, bpp, px = load(sys.argv[1])
opaque = 0
cols = {}
x0, y0, x1, y1 = w, h, 0, 0
for y in range(h):
    for x in range(w):
        k = (y * w + x) * bpp
        a = px[k + 3] if bpp == 4 else 255
        if a > 128:
            opaque += 1
            key = (px[k] // 32 * 32, px[k + 1] // 32 * 32, px[k + 2] // 32 * 32)
            cols[key] = cols.get(key, 0) + 1
            x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x), max(y1, y)
print('size', w, h, 'opaque', opaque, 'of', w * h, 'bbox', (x0, y0, x1, y1))
print('colors', sorted(cols.items(), key=lambda t: -t[1])[:6])
