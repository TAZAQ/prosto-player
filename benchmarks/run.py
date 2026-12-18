"""Measure release binaries on a private Xvfb display. See benchmarks/README.md."""

import argparse
import csv
import hashlib
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
from time import monotonic, sleep

from Xlib import X, display


def make_clip(path, size, rate):
    # The gray patch changes every frame. Read one pixel, not the entire framebuffer.
    subprocess.run([
        "ffmpeg", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s={size}:r={rate}",
        "-f", "lavfi", "-i", f"nullsrc=s=96x96:r={rate}", "-filter_complex",
        "[1]geq=lum='48+mod(N*37,160)':cb=128:cr=128[m];"
        "[0][m]overlay=x=W/4-w/2:y=H/2-h/2",
        "-t", "15", "-c:v", "libx264", "-threads", "4", "-preset", "veryfast",
        "-crf", "22", "-pix_fmt", "yuv420p", str(path),
    ], check=True)


def marker(window):
    return window.get_image(260, 305, 1, 1, X.ZPixmap, 0xffffffff).data[0]


def wait_for_frame(screen, player):
    pid_atom = screen.intern_atom("_NET_WM_PID")
    limit = monotonic() + 10
    while monotonic() < limit and player.poll() is None:
        for window in screen.screen().root.query_tree().children:
            pid = window.get_full_property(pid_atom, X.AnyPropertyType)
            if pid is None or pid.value[0] != player.pid or window.get_attributes().map_state != X.IsViewable:
                continue
            geom = window.get_geometry()
            assert (geom.width, geom.height) == (1040, 610), "Unexpected window size"
            if marker(window) > 30:
                return window
        sleep(0.004)
    raise RuntimeError(f"No video frame, player status {player.poll()}")


def cpu_time(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def sample(window, pid, seconds):
    previous = marker(window)
    times = []
    start_cpu = cpu_time(pid)
    start = monotonic()
    while monotonic() - start < seconds:
        current = marker(window)
        if current != previous:
            times.append(monotonic())
            previous = current
        sleep(0.003)
    elapsed = monotonic() - start
    cpu = 100 * (cpu_time(pid) - start_cpu) / elapsed
    return elapsed, cpu, times


def trial(screen, binary, clip):
    start = monotonic()
    player = subprocess.Popen([binary, clip], stderr=subprocess.DEVNULL)
    try:
        window = wait_for_frame(screen, player)
        startup = (monotonic() - start) * 1000
        sleep(3)  # let the controls disappear
        elapsed, cpu, frames = sample(window, player.pid, 4)
        gaps = [(b - a) * 1000 for a, b in zip(frames, frames[1:])]
        if len(gaps) < 2:
            raise RuntimeError("The video marker did not advance")
        status = Path(f"/proc/{player.pid}/status").read_text().splitlines()
        memory = {s.split(":")[0]: int(s.split()[1]) for s in status if s.startswith(("VmRSS:", "VmHWM:"))}
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        screen.sync()
        subprocess.run(["xdotool", "key", "space"], check=True)
        sleep(0.5)
        _, paused, changes = sample(window, player.pid, 1.5)
        if changes:
            raise RuntimeError("Playback continued during the pause sample")
        return dict(startup_ms=round(startup, 1), seconds=round(elapsed, 4),
                    frames=len(frames), observed_fps=round(len(frames) / elapsed, 2),
                    gap_p95_ms=round(statistics.quantiles(gaps, n=20, method="inclusive")[18], 2),
                    gap_max_ms=round(max(gaps), 2), cpu_pct=round(cpu, 2),
                    rss_kib=memory["VmRSS"], peak_kib=memory["VmHWM"], pause_cpu_pct=round(paused, 2))
    finally:
        player.terminate()
        player.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("players", nargs="+", help="label=/path/to/prosto-player")
    parser.add_argument("--runs", type=int, default=4)
    parser.add_argument("--profile", choices=["1080p24", "720p60"], default="1080p24")
    args = parser.parse_args()
    players = []
    for arg in args.players:
        label, name = arg.split("=", 1)
        path = Path(name).resolve(strict=True)
        players.append((label, path, hashlib.sha256(path.read_bytes()).hexdigest()))
    if args.runs < 1:
        parser.error("--runs must be positive")
    with tempfile.TemporaryDirectory() as tmp, args.output.open("x", newline="") as out:
        os.environ.update(HOME=tmp, XDG_RUNTIME_DIR=tmp, XDG_CACHE_HOME=tmp,
                          LIBGL_ALWAYS_SOFTWARE="1", WINIT_X11_SCALE_FACTOR="1")
        screen = display.Display()
        writer = None
        size, rate = ("1920x1080", 24) if args.profile == "1080p24" else ("1280x720", 60)
        clip = Path(tmp) / f"{size}-{rate}.mp4"
        make_clip(clip, size, rate)
        for run in range(1, args.runs + 1):
            for label, path, digest in players:
                data = trial(screen, path, clip)
                row = dict(run=run, label=label, size=size, fps=rate, sha256=digest,
                           bytes=path.stat().st_size, **data)
                if writer is None:
                    writer = csv.DictWriter(out, fieldnames=row, lineterminator="\n")
                    writer.writeheader()
                writer.writerow(row)
                out.flush()
                print(run, label, size, data, flush=True)
            players.append(players.pop(0))  # rotate which build runs first
        screen.close()


if __name__ == "__main__":
    main()
