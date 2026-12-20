<div align="center">

<img src="docs/icon.png" width="140" alt="YTPMic">

# 🎙️ YTPMic

### Живые YTP-эффекты для микрофона в Discord и играх

**Реверс · Заикание · Громкий микрофон · Автотюн · Хаос · Саундборд**

[![Version](https://img.shields.io/badge/Windows-v0.8.4-0078D6?logo=windows&logoColor=white)](../../releases/latest)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Rust](https://img.shields.io/badge/Rust-egui-CE422B?logo=rust&logoColor=white)
![Python](https://img.shields.io/badge/Python-не%20нужен-9A5422)
![Interface](https://img.shields.io/badge/interface-9%20языков-00A6A6)
![Status](https://img.shields.io/badge/status-предварительный%20релиз-orange)

**Один `.exe` без установки: держишь клавишу — и эффект звучит в Discord, играх и везде, где выбран микрофон VB-CABLE.**

[**📦 Скачать**](../../releases/latest)
&nbsp;•&nbsp;

<br>

<img src="docs/screenshots/effects.png" width="820" alt="Вкладка «Эффекты»">

</div>

---

## Использованные материалы и благодарности

| Проект | Автор / команда | Для чего использовался |
| --- | --- | --- |
| [egui / eframe](https://github.com/emilk/egui) | **emilk** | Окно, вкладки, ползунки и 3D-логотип на OpenGL |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | **pdeljanov** | Чтение WAV, MP3, OGG и FLAC для саундборда |
| [windows-rs](https://github.com/microsoft/windows-rs) | **Microsoft** | Звук MME, глобальные клавиши и функции Windows |
| [rfd](https://github.com/PolyMeilex/rfd) | **PolyMeilex** | Окно выбора звуков |
| [Fira Sans](https://github.com/mozilla/Fira) | **Mozilla / Carrois** | Шрифты интерфейса (SIL Open Font License 1.1) |
| [Simple Icons](https://github.com/simple-icons/simple-icons) | **Simple Icons** | Значки GitHub, Telegram и Discord во вкладке «О программе» |
| [VB-CABLE](https://vb-audio.com/Cable/) | **VB-Audio** | Виртуальный кабель, через который Discord слышит эффекты |

Логотип и значок YTP Mic — **Fable Checker**. Анимация логотипа сделана по мотивам звезды Telegram Premium.

**Спасибо авторам библиотек и шрифтов.** Полный список лицензий — в [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).

YTPMic — самостоятельная программа. Упоминание сторонних проектов не означает партнёрства или поддержки с их стороны.

## Что такое YTPMic

**YTPMic добавляет к голосу эффекты в духе YouTube Poop прямо во время разговора: реверс, заикание, торможение пластинки, орущий дешёвый микрофон, автотюн и случайный хаос.**

- **Клавиши работают в любом окне** — в игре, в Discord, в браузере. Обычные нажатия не блокируются.
- **Саундборд** с плейлистами — звуки играют в эфир вместе с голосом.
- **9 языков** интерфейса, по умолчанию как в Windows.

> YTPMic не заменяет VB-CABLE: чтобы Discord услышал эффекты, нужен виртуальный кабель.

## Быстрый запуск

1. Установите бесплатный [VB-CABLE](https://vb-audio.com/Cable/) и перезагрузите ПК.
2. Откройте [страницу релизов](../../releases/latest) и скачайте `YTPMic-0.8.4.zip` из раздела **Assets**.
3. **Распакуйте** архив и запустите **`YTPMic.exe`**.
4. Вкладка **«Устройства»**: микрофон — ваш микрофон, выход в эфир — **CABLE Input**.
5. **Discord** → Настройки → Голос и видео → Устройство ввода: **CABLE Output**.
6. Нажмите **«Старт»** внизу справа и держите **F1**.

> Программа без цифровой подписи, поэтому Windows может показать «Система Windows защитила ваш компьютер». Нажмите **«Подробнее»** → **«Выполнить в любом случае»**.

Если Discord обрезает эффекты, выключите в нём **шумоподавление**.

### Требования

- **Windows 10 или Windows 11**.
- **VB-CABLE**, чтобы эффекты слышали в Discord.

Любую клавишу можно сменить: нажмите на кнопку клавиши рядом с эффектом или звуком, потом нужную клавишу. Буквы и цифры тоже можно, но они сработают и когда вы пишете в чате.

## Где хранятся настройки

```text
%APPDATA%\YTP Mic\
└── settings.json
```

- Настройки сохраняются автоматически.
- Испорченный файл не удаляется, а переименовывается в `settings.broken.json`, и программа открывается с настройками по умолчанию.

<div align="center">

**by txmui** · [GitHub](https://github.com/txmu1) · [Telegram](https://t.me/TamuiSokolov) · [Discord](https://discord.com/users/897960977553825852)

</div>
