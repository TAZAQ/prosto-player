#!/bin/sh
# A paused frame must survive changing both window size and scaling on Mesa.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
ffmpeg -v error -f lavfi -i testsrc2=s=1280x720:r=24 -vf drawbox=x=580:y=300:w=120:h=120:c=gray:t=fill -t 15 -c:v libx264 -preset ultrafast "$tmp/movie.mkv"
localedef --no-archive -i ru_RU -f UTF-8 "$tmp/ru_RU.UTF-8"
export BROWSER="$tmp/browser"
printf '%s\n' '#!/bin/sh' 'echo "$1" >> "$XDG_RUNTIME_DIR/links"' > "$BROWSER"
chmod +x "$BROWSER"
XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp/config" WINIT_X11_SCALE_FACTOR=1 LIBGL_ALWAYS_SOFTWARE=1 timeout 45 xvfb-run -a -s '-screen 0 1600x900x24' sh -eu -c '
    LC_ALL=ru_RU.UTF-8 LOCPATH="$XDG_RUNTIME_DIR" GSETTINGS_BACKEND=memory "$1" "$2" &
    pid=$!
    win=$(timeout 10 xdotool search --sync --onlyvisible --name "movie.mkv.*Prosto Player" | head -1)
    test -n "$win"
    sleep 0.6
    # Sample the two pause bars and their gap against the gray patch.
    indicator() {
        import -window "$win" -crop "17x1+512+305" +repage \
            -format "%[fx:p{0,0}.g>0.75]%[fx:p{8,0}.g>0.75]%[fx:p{16,0}.g>0.75]" info:
    }
    test "$(indicator)" = 000
    xdotool windowfocus --sync "$win" key space sleep 0.1
    test "$(indicator)" = 101
    sleep 0.5
    test "$(indicator)" = 000
    xdotool key k sleep 0.1
    test "$(indicator)" = 111
    xdotool key space
    # Even cancelling the GTK dialog used to break fractional mpv seek arguments.
    xdotool key ctrl+o
    dialog=$(timeout 8 xdotool search --sync --onlyvisible --classname "^prosto-player$" | head -1)
    test -n "$dialog"
    test "$dialog" != "$win"
    test "$(xdotool getwindowname "$dialog")" = "Open media files"
    xdotool windowfocus --sync "$dialog" key Escape
    sleep 0.4
    xdotool windowfocus --sync "$win" mousemove --window "$win" 775 539 sleep 0.2 click 1
    played() {
        import -window "$win" -crop "1x1+$1+539" -format "%[fx:r>0.85&&g<0.15&&b<0.35]" info:
    }
    sleep 0.6
    test "$(played 620)" = 1
    xdotool key Left
    sleep 0.6
    test "$(played 620)" = 0
    test "$(played 350)" = 1
    # The first click of a double-click must never resume a paused frame.
    frame() {
        import -window "$win" -crop "480x240+200+150" -depth 8 rgb:- | cksum
    }
    paused=$(frame)
    xdotool mousemove --window "$win" 420 300 sleep 0.2 click --repeat 2 --delay 140 1 sleep 0.4 key Escape sleep 0.4
    test "$(frame)" = "$paused"
    xdotool key period sleep 0.35
    test "$(frame)" != "$paused"
    xdotool key comma sleep 0.45
    test "$(frame)" = "$paused"
    for size in "1040 610" "480 300" "1470 630" "1280 720" "1040 610"; do
        xdotool windowmove "$win" 0 0 windowsize "$win" $size
        for mode in original crop stretch; do
            sleep 0.35
            mean=$(import -window "$win" -format "%[fx:mean]" info:)
            echo "$size $mode $mean"
            awk -v mean="$mean" "BEGIN { exit !(mean > 0.2) }"
            xdotool key a
        done
    done
    # Open About at minimum size, follow both links and switch to Russian.
    xdotool windowsize "$win" 480 300 sleep 0.4
    for pos in "397 264" "235 192" "258 135" "258 173" "120 38" "235 160" "235 184"; do
        xdotool mousemove --window "$win" $pos sleep 0.2 click 1 sleep 0.2
    done
    grep -Fxq https://github.com/TAZAQ/prosto-player "$XDG_RUNTIME_DIR/links"
    grep -Fxq https://github.com/TAZAQ "$XDG_RUNTIME_DIR/links"
    test "$(cat "$XDG_CONFIG_HOME/prosto-player/language")" = ru
    xdotool key Escape windowsize "$win" 1040 610 sleep 0.4
    # Explorer may deliver one selection as concurrent, single-file launches.
    jobs=""
    for i in 10 2 1; do
        path="$XDG_RUNTIME_DIR/Серия $i.mkv"
        ln "$2" "$path"
        "$1" "$path" &
        jobs="$jobs $!"
    done
    for job in $jobs; do wait "$job"; done
    for i in 1 2 10; do
        if [ "$i" != 1 ]; then xdotool key n; fi
        timeout 4 xdotool search --sync --onlyvisible --name " $i[.]mkv.*Prosto Player" >/dev/null
        test "$(xdotool getwindowname "$win")" = "Серия $i.mkv — Prosto Player"
        test "$(xdotool search --onlyvisible --name "Prosto Player")" = "$win"
    done
    xdotool mousemove --window "$win" 1013 28 sleep 0.2 click 1
    wait "$pid"
    GSETTINGS_BACKEND=memory "$1" &
    pid=$!
    win=$(timeout 8 xdotool search --sync --onlyvisible --name "^Prosto Player$" | head -1)
    xdotool windowfocus --sync "$win" sleep 0.4 key ctrl+o
    dialog=$(timeout 8 xdotool search --sync --onlyvisible --name "^Открыть медиафайлы$" | head -1)
    test -n "$dialog"
    xdotool windowfocus --sync "$dialog" key Escape sleep 0.4
    xdotool mousemove --window "$win" 1013 28 sleep 0.2 click 1
    wait "$pid"
' sh "${CARGO_TARGET_DIR:-target}/debug/prosto-player" "$tmp/movie.mkv"
