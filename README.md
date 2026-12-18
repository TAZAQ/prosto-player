# Prosto Player

Локальный аудио- и видеоплеер на Rust для Windows 11 x64 и Ubuntu 24.04 x64. Интерфейс на egui, видео выводится через OpenGL. Декодированием занимается libmpv с библиотеками FFmpeg. Ставить отдельную программу ffmpeg для просмотра не нужно.

**[Скачать последнюю версию](https://github.com/TAZAQ/prosto-player/releases/latest)** · [Установка и сборка](packaging/README.md) · [Бенчмарки и исходные замеры](benchmarks/README.md)

![Окно Prosto Player с меню настроек](docs/player.png)

## Какой файл скачать

Открой раздел **Assets** на [странице релиза](https://github.com/TAZAQ/prosto-player/releases/latest). Для скачивания не нужен аккаунт GitHub.

| Система | Файл |
| --- | --- |
| Windows 11 | `windows-x64.exe` — установщик с регистрацией в системе |
| Windows 11 без установки | `windows-x64-portable.zip` — распакуй целиком и запусти `prosto-player.exe` |
| Ubuntu 24.04 | `amd64.deb` — установи через APT вместе с зависимостями |
| Linux x64 с установленными библиотеками | `linux-x64.tar.gz` — архив с исполняемым файлом |

Контрольные суммы находятся в `SHA256SUMS`. Промежуточные сборки ветки `main` доступны в [Actions](https://github.com/TAZAQ/prosto-player/actions/workflows/build.yml). [Code signing policy](#code-signing-policy) · [Privacy policy](#privacy-policy)

## Как открыть файлы

Перетащи на окно видео, музыку, папку или плейлист. Первый файл начнёт играть, следующие встанут в очередь. Если что-то уже играет, новые файлы добавятся в конец. Через **Ctrl+O** можно сразу перейти к первому из выбранных файлов. Через **L** открой плейлист, чтобы выбрать трек, добавить файлы кнопкой «+» или убрать их из очереди. Удаление из очереди сохраняет файлы на диске.

Если выделить несколько файлов в проводнике и нажать Enter, они попадут в один плейлист. Уже открытое окно выйдет на передний план. Плеер сохранит прежнюю очередь и начнёт с первого нового файла. Нажми **L**, чтобы увидеть список.

Когда файловый менеджер передаёт пути одной командой, плеер сохраняет их порядок. Если он запускает программу для каждого файла отдельно, плеер объединяет запуски с интервалом до 200 мс и сортирует файлы по имени с учётом чисел. Например, серия 2 идёт перед серией 10.

Плеер принимает пути и из командной строки. Например, `prosto-player "Серия 1.mkv" "Серия 2.mkv"`. В файловом менеджере выбери Prosto Player как приложение по умолчанию для своего формата. Тогда файл или плейлист откроется по Enter.

Папки читаются на один уровень, с числовой сортировкой имён. Поддерживаются локальные M3U, M3U8 и PLS в UTF-8 размером до 8 МиБ. Относительные пути считаются от каталога плейлиста. Недоступные записи, вложенные плейлисты и интернет-ссылки пропускаются.

## Управление

| Действие | Клавиша или кнопка |
| --- | --- |
| Пауза и продолжение | Пробел, K или щелчок по видео |
| Перемотка на 5 секунд | ← и → |
| Громкость | ↑ и ↓ или колёсико |
| Выключить звук | M |
| Предыдущий и следующий файл | P и N |
| Плейлист | L |
| Во весь экран | F, F11 или двойной щелчок |
| Закрыть меню или выйти из полноэкранного режима | Esc |
| Поверх остальных окон | T или значок булавки |
| Переключить формат кадра | A или шестерёнка |
| Скорость от 0,25× до 3× | Нажми на значение скорости, двигай ползунок или меняй шагами по 0,05 клавишами «,» и «.» |

В настройках по умолчанию включено **Стерео**. Многоканальные дорожки сводятся в два канала. Выключи переключатель, чтобы система и libmpv выбирали схему каналов автоматически. Подробнее в [описании аудиоканалов mpv](https://mpv.io/manual/stable/#options-audio-channels).

**Весь кадр** сохраняет пропорции без обрезки. **21:9 · Обрезать края** заполняет сверхширокий экран с сохранением пропорций. Для 2560×1080 и 3440×1440 используется фактическое соотношение сторон окна. **21:9 · Растянуть** показывает всё изображение и меняет пропорции.

Второй запуск передаёт пути первому через локальное соединение на `127.0.0.1`. Ключ для проверки соединения создаётся заново при каждом старте основного окна. Служебные файлы в профиле пользователя не содержат имён медиафайлов.

Настройки и очередь действуют до выхода. Для закрепления поверх окон на Linux плеер использует X11 или XWayland при наличии. В сеансе только с Wayland закрепление недоступно.

## Сборка и проверки

После установки [сборочных зависимостей](packaging/README.md) запусти из корня проекта

```sh
cargo run --locked -- "/путь/к/файлу.mkv"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Дополнительный тест генерирует FLAC 5.1, проверяет два выходных канала, переход к следующему треку и перемотку после завершения. Он использует виртуальный аудиовыход. Графический тест проверяет перемотку мышью и клавиатурой после открытия диалога GTK с русской локалью, изменение размера окна и формата кадра, а также открытие трёх файлов отдельными процессами в одном окне.

```sh
sudo apt install ffmpeg xvfb xauth xdotool imagemagick locales
cargo test --locked -- --ignored
./tests/render.sh
```

## Заготовка для плагинов

В [src/plugins.rs](src/plugins.rs) есть реестр встроенных источников `SOURCES`. Каждый источник получает `&mut egui::Ui` в панели плейлиста. Он возвращает `None`, пока нет результата, `Some(Ok(paths))` с путями к готовым локальным файлам либо `Some(Err(message))` для сообщения об ошибке. Долгие операции выноси из потока интерфейса и вызывай `ctx.request_repaint()` при завершении. Для подключения добавь функцию в реестр и пересобери плеер. Реестр пуст, загрузчиков и исполнения внешних скриптов нет.

## Code signing policy

The Windows releases through v0.1.5 are unsigned. Prosto Player is seeking approval from the SignPath Foundation. The following credit will apply only to releases signed under this program.

> Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

[@TAZAQ](https://github.com/TAZAQ) is the sole maintainer, committer, reviewer and signing approver. The maintainer reviews external contributions before merging, uses two-factor authentication and will manually approve each signing request after checking its source tag and [GitHub Actions build](.github/workflows/build.yml).

Signing requests will cover only the player and installer built from this repository. The installer and portable ZIP also include an upstream [libmpv DLL](https://github.com/zhongfly/mpv-winbuild), which is outside the scope of our signing requests.

## Privacy policy

Prosto Player has no telemetry or automatic update checks. It does not send files, playback history or personal data to other systems unless explicitly requested by the user. The player uses libmpv to play local media. When another file is opened, its path is passed to the running player over a loopback connection (`127.0.0.1`) on the same computer. The playlist is kept in memory.
