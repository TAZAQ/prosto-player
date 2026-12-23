# Установка Prosto Player

[Скачай установщик из последнего релиза](https://github.com/TAZAQ/prosto-player/releases/latest). Оба установщика добавляют плеер в меню приложений и в «Открыть с помощью». Чтобы Enter открывал файл в Prosto Player, один раз выбери его по умолчанию для нужного типа файлов. Установщики сохраняют твой текущий выбор.

## Ручная установка в профиле

Если плеер установлен вручную без sudo, запускай **Prosto Player** из меню приложений или командой `prosto-player`. Для этого варианта установка DEB не нужна. Частная копия libmpv и трёх недостающих библиотек хранится вместе с программой и не обновляется через APT.

Для удаления этой версии или перехода на DEB закрой плеер, убери файл `~/.local/bin/prosto-player`, каталог `~/.local/lib/prosto-player` и ярлык `~/.local/share/applications/prosto-player.desktop`. Затем выполни `update-desktop-database ~/.local/share/applications`. Пользовательский ярлык имеет приоритет над системным.

## Ubuntu 24.04

Для обновлений через `apt upgrade` один раз [подключи репозиторий Prosto Player](apt/README.md). Если предпочитаешь устанавливать обновления вручную, скачай DEB и выполни в каталоге загрузки

```sh
sudo apt install --no-install-recommends ./prosto-player_0.1.10_amd64.deb
```

Если APT пишет, что пользователь `_apt` не может прочитать файл из домашнего каталога, проверь установленную версию командой `dpkg-query -W prosto-player`. Если версия уже обновилась, повторять установку не нужно. Чтобы избежать уведомления при следующей установке, скопируй DEB в доступный для чтения каталог, например `/tmp`. Менять права на домашний каталог не требуется.

В [файловом менеджере Ubuntu](https://help.ubuntu.com/stable/ubuntu-help/files-open.html) выбери «Открыть с помощью» → Prosto Player и отметь его как приложение по умолчанию. Для удаления выполни `sudo apt remove prosto-player`.

## Windows 11 x64

Закрой плеер и запусти `prosto-player-0.1.10-windows-x64.exe`. Удалять предыдущую версию перед обновлением не нужно. Автоматической проверки обновлений пока нет.

Для переносной версии распакуй ZIP целиком и запусти `prosto-player.exe` рядом с `libmpv-2.dll`.

Установщик работает без прав администратора, кладёт плеер и libmpv в `%LOCALAPPDATA%\Programs\Prosto Player`. Если система сообщает об отсутствии `vulkan-1.dll`, обнови драйвер видеокарты с поддержкой Vulkan.

В [параметрах Windows](https://support.microsoft.com/ru-ru/windows/apps/change-default-apps-in-windows) открой «Приложения» → «Приложения по умолчанию» → Prosto Player. Для удаления закрой плеер и выбери его в разделе «Установленные приложения».

## Сборка установщиков на Ubuntu 24.04

Нужны актуальный стабильный Rust (от 1.89) через rustup и исходники проекта. Запускай команды из корня проекта. Пакеты появятся в `dist/`.

Для Ubuntu выполни

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libegl-dev libmpv-dev libxkbcommon-x11-0 desktop-file-utils
./packaging/deb.sh
```

Для Windows x64 выполни

```sh
sudo apt install gcc-mingw-w64-x86-64 nsis 7zip python3
rustup target add x86_64-pc-windows-gnu
python3 packaging/windows.py
```

Скрипт загружает последнюю [стороннюю сборку libmpv от zhongfly](https://github.com/zhongfly/mpv-winbuild) для x86_64 с пометкой LGPL, сверяет SHA-256 по данным GitHub и распаковывает две библиотеки в `target/windows-libmpv/`. Чтобы повторно собрать с той же версией без запроса к GitHub, укажи `MPV_LIBRARY_DIR` с файлами `libmpv.dll.a` и `libmpv-2.dll`.

```sh
MPV_LIBRARY_DIR="$PWD/target/windows-libmpv" python3 packaging/windows.py
```

В локальной сборке 0.1.4 использована библиотека из `mpv-dev-lgpl-x86_64-20261217-git-af46702b05.7z` с SHA-256 `8731bbbfa08b2359b45eb53579ac22e37c1637cbf1bcdafd10f423db8ff1f61c`. Сам установщик не подписан. Версию библиотеки в сборке GitHub можно найти в журнале шага **Cross-compile and package Windows**.

## Публикация релиза

Обычная отправка в `main` и ручной запуск [workflow](../.github/workflows/build.yml) создают сборки в Actions. Для выпуска обнови версию пакета в `Cargo.toml` и `Cargo.lock`, отправь изменения в `main` и создай подписанный GPG-тег на проверенном коммите. Например, для версии 0.1.10 выполни

```sh
git tag -s v0.1.10 -m "Описание изменений"
git push origin v0.1.10
```

Для тега `vX.Y.Z` workflow сверяет версию, запускает тесты и собирает пакеты. После успеха обеих сборок он проверяет контрольные суммы и публикует GitHub Release с описанием из тега, четырьмя файлами для скачивания и общим `SHA256SUMS`.

Затем [workflow APT](apt/README.md#сопровождение) проверяет подписанный тег, добавляет в релиз подпись списка контрольных сумм и обновляет GitHub Pages. Проверяй оба запуска перед объявлением релиза. Для тестов и устройства плеера см. [руководство разработчика](../docs/development.md).
