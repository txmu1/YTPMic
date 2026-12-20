#!/bin/bash
# Снимки всех вкладок YTPMic v0.8.4 под Xvfb (тестовая сборка с синтетическим голосом), RU + другие языки. 19.12.2026
D=/data/agent/workspaces/agt_xazbmh24l7p6/ytp_chaos
BIN=$D/app/target/debug/ytp_mic
OUT=$D/shots2
mkdir -p "$OUT"
H=$D/testhome
python3 -I $D/make_test_home.py "$H" >/dev/null
Xvfb :93 -screen 0 1700x1800x24 -nolisten tcp >/dev/null 2>&1 &
echo $! > $D/xvfb3.pid
sleep 2
shot() { # имя вкладка маска язык высота [доп. переменные]
  local name=$1 tab=$2 mask=$3 lng=$4 hgt=$5; shift 5
  env DISPLAY=:93 HOME="$H" LANG="$lng" LIBGL_ALWAYS_SOFTWARE=1 YTP_TAB=$tab YTP_ACTIVE=$mask YTP_WIN_H=$hgt YTP_SHOT="$OUT/$name.png" "$@" timeout 90 "$BIN" >"$OUT/$name.log" 2>&1
  echo "$name: exit $? $(stat -c %s "$OUT/$name.png" 2>/dev/null)"
}
shot 1_effects effects 4112 ru_RU.UTF-8 780
shot 1_effects_full effects 4112 ru_RU.UTF-8 1780
shot 2_soundboard pads 0 ru_RU.UTF-8 780
shot 3_saves saves 0 ru_RU.UTF-8 780
shot 4_devices devices 0 ru_RU.UTF-8 860
shot 5_about about 0 ru_RU.UTF-8 780
shot 6_vbcable effects 0 ru_RU.UTF-8 780 YTP_NO_CABLE=1
shot 7_effects_en effects 4112 en_US.UTF-8 780
shot 8_effects_uk effects 4112 uk_UA.UTF-8 780
shot 9_effects_es effects 4112 es_ES.UTF-8 780
shot 10_effects_de effects 4112 de_DE.UTF-8 780
shot 11_effects_fr effects 4112 fr_FR.UTF-8 780
shot 12_effects_pl effects 4112 pl_PL.UTF-8 780
shot 13_effects_pt effects 4112 pt_BR.UTF-8 780
shot 14_effects_tr effects 4112 tr_TR.UTF-8 780
shot 15_bind effects 0 ru_RU.UTF-8 780 YTP_BIND=2
shot 16_devices_tr devices 0 tr_TR.UTF-8 860
shot 17_saves_de saves 0 de_DE.UTF-8 780
shot 18_narrow_pl effects 4112 pl_PL.UTF-8 660 YTP_WIN_W=980
shot 19_narrow_devices_de devices 0 de_DE.UTF-8 660 YTP_WIN_W=980
shot 20_vbcable_fr effects 0 fr_FR.UTF-8 780 YTP_NO_CABLE=1
shot 22_wide effects 4112 ru_RU.UTF-8 860 YTP_WIN_W=1600
python3 -I $D/tools/make_rebind_home.py "$H" "$D/testhome_rebind" >/dev/null
H0=$H; H=$D/testhome_rebind
shot 23_rebind effects 0 ru_RU.UTF-8 1780
H=$H0
kill "$(cat $D/xvfb3.pid)"
