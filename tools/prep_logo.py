import sys
# Логотип YTP Mic (от Fable Checker) для встраивания в exe: уменьшение в 3 раза с учётом прозрачности → сырые RGBA,
# значок окна 64×64 из кляксы, основной цвет кляксы. Только стандартная библиотека. 19.12.2026
sys.path.insert(0, '/data/agent/workspaces/agt_xazbmh24l7p6/ytp_chaos')
import png_info  # noqa: E402  (печатает сводку по первому аргументу)

src, out_dir = sys.argv[1], sys.argv[2]
w, h, bpp, px = png_info.load(src)

def down(x0, y0, x1, y1, ow, oh):
    """Усреднение блоков с премультипликацией альфы."""
    out = bytearray(ow * oh * 4)
    sw, sh = (x1 - x0) / ow, (y1 - y0) / oh
    for oy in range(oh):
        for ox in range(ow):
            ax, ay = int(x0 + ox * sw), int(y0 + oy * sh)
            bx, by = max(ax + 1, int(x0 + (ox + 1) * sw)), max(ay + 1, int(y0 + (oy + 1) * sh))
            r = g = b = a = n = 0
            for y in range(ay, min(by, h)):
                for x in range(ax, min(bx, w)):
                    k = (y * w + x) * bpp
                    al = px[k + 3] if bpp == 4 else 255
                    r += px[k] * al
                    g += px[k + 1] * al
                    b += px[k + 2] * al
                    a += al
                    n += 1
            i = (oy * ow + ox) * 4
            if a:
                out[i:i + 4] = bytes((r // a, g // a, b // a, a // max(n, 1)))
    return out

lw, lh = w // 3, h // 3
open(out_dir + '/logo_%dx%d.rgba' % (lw, lh), 'wb').write(down(0, 0, w, h, lw, lh))
# значок: квадрат вокруг кляксы (левая часть логотипа)
side = h
open(out_dir + '/icon_64.rgba', 'wb').write(down(0, 0, side, side, 64, 64))
# основной цвет кляксы: непрозрачные пиксели слева, не белые
cols = {}
for y in range(h):
    for x in range(min(w, side)):
        k = (y * w + x) * bpp
        if bpp == 4 and px[k + 3] < 250:
            continue
        r, g, b = px[k], px[k + 1], px[k + 2]
        if r > 200 and g > 200 and b > 200:
            continue
        key = (r // 8 * 8, g // 8 * 8, b // 8 * 8)
        cols[key] = cols.get(key, 0) + 1
top = sorted(cols.items(), key=lambda t: -t[1])[:5]
print('logo', lw, lh, 'top colors', top)
