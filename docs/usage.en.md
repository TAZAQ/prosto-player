# Prosto Player user guide

[Русский](usage.md) · [Downloads](https://tazaq.github.io/prosto-player/#download)

## Getting started

On Windows 11, close the player and run the EXE installer. You can install over an older version. For a portable copy, extract the ZIP and keep `prosto-player.exe` and `libmpv-2.dll` together.

On Ubuntu 24.04, open the downloaded DEB with the system installer or [set up APT](#apt-updates) for updates.

The interface starts in English. Click the gear and select **Language → Русский** to switch to Russian. Select **Язык → English** to switch back. Prosto Player saves your language on this computer. Other settings and the playlist last until you close the player.

## About

Click the gear and select **About** to see the installed version and license. The project and author links open in your browser.

## Play files and folders

Drop files or a folder into the window. Playback starts with the first file. If something is already playing, the new items go to the end of the queue. Press **Ctrl+O** to start playing a new selection immediately. Press **L** to see the playlist, add files with **+** or remove entries without deleting files.

Set Prosto Player as the default app for your file type. Select multiple files and press Enter to play them in one window. If your file manager launches a separate process for each file, the player groups those launches and sorts filenames so that episode 2 comes before episode 10.

Folders are read one level deep. Local M3U, M3U8 and PLS playlists must use UTF-8 and be at most 8 MiB. Relative paths start in the playlist folder. Remote URLs, missing files and nested playlists are skipped.

## Music

When a file has no video, the logo pulses with the bass and the bars around it show the loudness. New levels appear next to the logo and travel to the edges. The picture comes to rest when you pause or reach the end of the playlist. The sound itself is not changed.

The logo stays still if the recording has little bass, such as an audiobook. Bluetooth headphones play the sound later, so the logo may run ahead of the beat.

## Controls

| Action | Shortcut |
| --- | --- |
| Play or pause | Space, K or click the video |
| Previous or next frame while paused | Comma or period without Shift |
| Seek 5 seconds | ← or → |
| Volume | ↑, ↓ or mouse wheel |
| Mute or unmute | M |
| Previous or next file | P or N |
| Playlist | L |
| Full screen | F, F11 or double-click |
| Close menu or exit full screen | Esc |
| Always on top | T or the pin icon. Requires X11 or XWayland on Linux |
| Fit, crop or stretch to 21:9 | A |
| Playback speed from 0.25× to 3× | Click the speed or use Shift + comma and Shift + period for 0.05 steps |

When you pause or resume a video, an icon appears in the center for about half a second. Stepping through frames clears the icon immediately.

Double-click the video to toggle full screen without changing playback. A single click takes effect after a short delay. Press Space or the play button to pause immediately.

**Stereo** mixes multichannel audio down to two channels for headphones. Turn it off in Settings for automatic channel selection.

## APT updates

On Ubuntu amd64, close the player and run the following commands. If you already have the source code, run the last command from the project root.

```sh
git clone --depth 1 https://github.com/TAZAQ/prosto-player.git
cd prosto-player
./packaging/apt/install.sh
```

The [script](../packaging/apt/install.sh) uses Bash, curl, GnuPG and sudo. It verifies the maintainer’s signature on the repository key, replaces `/etc/apt/keyrings/prosto-player.asc` and `/etc/apt/sources.list.d/prosto-player.sources`, then installs or upgrades the player. To update just the player later, run `sudo apt update` followed by `sudo apt install --only-upgrade prosto-player`.

## Verify downloads

Check the project key fingerprint against an independent trusted copy before using it. The project key is `FA6F6D80AD56D78F45989FD05A7D04897E382468`. The maintainer’s key is `52DBBE5FA377F91248EECD0627C4701B86DD4098`.

Download the [project key](../packaging/apt/prosto-player.asc), your package, `SHA256SUMS` and `SHA256SUMS.asc` from the [same release](https://github.com/TAZAQ/prosto-player/releases/latest) into a clean folder. On Linux, run these commands from that folder.

```sh
gpg --show-keys --fingerprint prosto-player.asc
gpg --dearmor --output prosto-player.gpg prosto-player.asc
gpgv --keyring ./prosto-player.gpg SHA256SUMS.asc SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
```

Check for a valid signature and an `OK` result for your package. These checks cover Windows downloads too. Windows may still show “Unknown publisher” because the installer has no Authenticode signature.
