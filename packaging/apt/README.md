# Обновления Prosto Player через APT

[Репозиторий](https://tazaq.github.io/prosto-player/#apt) для Ubuntu 24.04 amd64 содержит пакет `prosto-player` из последнего стабильного релиза. Если ты уже установил DEB, удалять его перед подключением источника не нужно.

## Подключить один раз

Закрой плеер. Если исходники уже на компьютере, из корня проекта выполни только последнюю команду.

```sh
git clone --depth 1 https://github.com/TAZAQ/prosto-player.git
cd prosto-player
./packaging/apt/install.sh
```

[Скрипт](install.sh) использует Bash, curl, GnuPG и sudo. Сначала он [проверяет подпись](verify-key.sh) автора на открытом ключе проекта. Затем устанавливает ключ в `/etc/apt/keyrings/prosto-player.asc`, добавляет [источник](prosto-player.sources) в `/etc/apt/sources.list.d/prosto-player.sources` и устанавливает или обновляет плеер. Эти два файла заменяются при повторном запуске. Поле `Signed-By` привязывает ключ к конкретному источнику.

Проверь, откуда APT берёт пакет, командой `apt-cache policy prosto-player`. Если запускается старая ручная установка, проверь [приоритет ярлыков](../README.md#ручная-установка-в-профиле).

## Обновить

```sh
sudo apt update
sudo apt upgrade
```

Вторая команда обновляет и другие пакеты. Чтобы обновить только плеер, вместо неё выполни `sudo apt install --only-upgrade prosto-player`.

## Проверить подпись

Сверь отпечатки по независимому доверенному каналу, особенно при первом подключении.

| Ключ | Отпечаток |
| --- | --- |
| Автор, подпись тега и подтверждение открытого ключа | `52DBBE5FA377F91248EECD0627C4701B86DD4098` |
| [Открытый ключ проекта](prosto-player.asc) | `FA6F6D80AD56D78F45989FD05A7D04897E382468` |
| Подписывающий подключ проекта | `C3459B9747403A452CA756C6B33B96FB41CE5D09` |

Для ручной проверки скачай из [релиза](https://github.com/TAZAQ/prosto-player/releases/latest) нужный пакет, `SHA256SUMS` и `SHA256SUMS.asc` в отдельную папку. После подключения источника выполни в этой папке

```sh
gpg --dearmor --output prosto-player.gpg /etc/apt/keyrings/prosto-player.asc
gpgv --keyring ./prosto-player.gpg SHA256SUMS.asc SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
```

Продолжай установку только после успешной проверки подписи и строки `OK` для нужного файла. Подпись списка действует и для Windows-файлов, но не заменяет Authenticode.

[![Как Ubuntu проверяет обновления](../../docs/apt.svg)](../../docs/apt.svg)

## Отключить источник

```sh
sudo rm /etc/apt/sources.list.d/prosto-player.sources /etc/apt/keyrings/prosto-player.asc
sudo apt update
```

Плеер останется установленным. Для удаления самого приложения выполни `sudo apt remove prosto-player`.

## Сопровождение

После выпуска [основной workflow](../../.github/workflows/build.yml) передаёт SHA-256 файла `SHA256SUMS` в [workflow APT](../../.github/workflows/apt.yml) на `main`. Он проверяет подпись тега и ключа, сверяет файлы релиза и поля DEB, создаёт индекс и подписывает `InRelease`, `Release.gpg` и `SHA256SUMS.asc`. Последняя подпись добавляется в GitHub Release. На Pages попадает только содержимое каталога `site`. В репозитории доступна последняя стабильная версия, прежние пакеты остаются в Releases.

Секрет `APT_SIGNING_SUBKEY` окружения `apt-signing` содержит только подписывающий подключ проекта. Доступ разрешён для ветки `main`. Подключ действует до **17 декабря 2028 года, 21:05 UTC**. До истечения срока обнови его у владельца, обнови экспорт открытого ключа, отдельную подпись автора, секрет и инструкции. Сообщи пользователям о необходимости обновить ключ в `/etc/apt/keyrings`.

Для повторной публикации используй SHA-256 исходного манифеста из проверенной сборки. Запусти **Publish signed APT repository** вручную на `main` с этим значением в `manifest_sha256`. Существующая подпись проверяется и сохраняется. Если контрольные суммы расходятся, выясни причину до повторной публикации.

Проверка с изолированным состоянием APT без установки пакетов из корня проекта

```sh
./tests/apt.sh https://tazaq.github.io/prosto-player 0.1.10
```

Вместо `0.1.10` укажи текущую версию. Подробнее о механизме проверки в [apt-secure](https://manpages.ubuntu.com/manpages/noble/man8/apt-secure.8.html) и [sources.list](https://manpages.ubuntu.com/manpages/noble/man5/sources.list.5.html).
