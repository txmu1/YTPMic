import json, math, os, struct, sys
# Тестовый HOME для снимков окна: несколько WAV-звуков, сейв с кнопками саундборда и двумя наборами. 19.12.2026
home = sys.argv[1]
snd = os.path.join(home, 'sounds')
os.makedirs(snd, exist_ok=True)
os.makedirs(os.path.join(home, '.config', 'ytp-mic'), exist_ok=True)

def wav(path, secs, f):
    rate = 44100
    n = int(rate * secs)
    data = b''.join(struct.pack('<h', int(12000 * math.sin(2 * math.pi * f * i / rate))) for i in range(n))
    hdr = b'RIFF' + struct.pack('<I', 36 + len(data)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, rate, rate * 2, 2, 16) + b'data' + struct.pack('<I', len(data))
    open(path, 'wb').write(hdr + data)

names = [('Бульк', 0.4, 330), ('Вау', 1.2, 220), ('Барабанная дробь', 3.0, 110), ('Сирена', 5.0, 660), ('Ой всё', 0.8, 440), ('Аплодисменты', 7.0, 880)]
pads = []
keys = ['Num 1', 'Num 2', 'Num 3', None, 'Mouse 4', None]
for (name, secs, f), key in zip(names, keys):
    p = os.path.join(snd, name + '.wav')
    wav(p, secs, f)
    pads.append({'name': name, 'path': p, 'key': key, 'volume': 100.0})
pads[3]['volume'] = 70.0
default_effects = [{'key': 'F%d' % i, 'strength': 100.0} for i in range(1, 13)]
default_effects[5]['strength'] = 60.0
sound = {'effects': default_effects, 'fragment_ms': 280.0, 'root': 0, 'mode': 0, 'correction': 100.0, 'f3_boost': 100.0, 'f3_bass_hz': 90.0, 'f3_bass_db': 18.0, 'f3_drive': 40.0, 'f3_cheap': False, 'latch': False, 'pitch': 0.0}
stream = dict(sound, fragment_ms=420.0, root=9, mode=2, latch=True)
s = {
    'input': None, 'output': 'CABLE Input (VB-Audio Virtual Cable)', 'sound': sound, 'pads': pads, 'pad_volume': 100.0,
    'presets': [{'name': 'Стрим', 'sound': stream}, {'name': 'Дискорд с друзьями', 'sound': sound}],
    'vbcable_dont_remind': False,
}
json.dump(s, open(os.path.join(home, '.config', 'ytp-mic', 'settings.json'), 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
print('ok', len(pads))
