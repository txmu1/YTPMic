import sys
# Контур логотипа txmui → многоугольник для 3D-модели (обход границы маски + упрощение Рамера — Дугласа — Пекера).
# Печатает вершины в координатах модели: центр в нуле, высота 2, ось Y вверх, обход против часовой. 19.12.2026
sys.path.insert(0, '/data/agent/workspaces/agt_xazbmh24l7p6/ytp_chaos')
from png_info import load  # noqa: E402

w, h, bpp, px = load(sys.argv[1])
inside = lambda x, y: 0 <= x < w and 0 <= y < h and px[(y * w + x) * bpp + 3] > 127

# Обход Мура по граничным пикселям, начиная с самого верхнего левого.
start = next((x, y) for y in range(h) for x in range(w) if inside(x, y))
dirs = [(-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1)]
contour = [start]
cur, back = start, 0
for _ in range(200000):
    found = False
    for k in range(8):
        d = (back + 1 + k) % 8
        nx, ny = cur[0] + dirs[d][0], cur[1] + dirs[d][1]
        if inside(nx, ny):
            back = (d + 4) % 8
            cur = (nx, ny)
            found = True
            break
    if not found or cur == start:
        break
    contour.append(cur)

def rdp(pts, eps):
    if len(pts) < 3:
        return pts
    (x0, y0), (x1, y1) = pts[0], pts[-1]
    dx, dy = x1 - x0, y1 - y0
    norm = (dx * dx + dy * dy) ** 0.5 or 1.0
    best, idx = 0.0, 0
    for i in range(1, len(pts) - 1):
        d = abs(dy * pts[i][0] - dx * pts[i][1] + x1 * y0 - y1 * x0) / norm
        if d > best:
            best, idx = d, i
    if best > eps:
        return rdp(pts[:idx + 1], eps)[:-1] + rdp(pts[idx:], eps)
    return [pts[0], pts[-1]]

# замкнутый контур: делим на две половины по самой дальней точке
far = max(range(len(contour)), key=lambda i: (contour[i][0] - start[0]) ** 2 + (contour[i][1] - start[1]) ** 2)
simp = rdp(contour[:far + 1], 2.0)[:-1] + rdp(contour[far:] + [contour[0]], 2.0)[:-1]
xs = [p[0] for p in contour]
ys = [p[1] for p in contour]
cx, cy = (min(xs) + max(xs) + 1) / 2, (min(ys) + max(ys) + 1) / 2
s = 2.0 / (max(ys) - min(ys) + 1)
pts = [((x + 0.5 - cx) * s, -(y + 0.5 - cy) * s) for x, y in simp]
area = sum(pts[i][0] * pts[(i + 1) % len(pts)][1] - pts[(i + 1) % len(pts)][0] * pts[i][1] for i in range(len(pts))) / 2
if area < 0:
    pts.reverse()
print('// %d вершин, граница %d пикселей, площадь %.3f' % (len(pts), len(contour), abs(area)))
print('pub const LOGO: [[f32; 2]; %d] = [' % len(pts))
for x, y in pts:
    print('    [%.4f, %.4f],' % (x, y))
print('];')
