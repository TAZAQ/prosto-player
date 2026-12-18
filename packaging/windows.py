"""Build the x64 GNU target and a per-user Windows installer."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib
from urllib.request import Request, urlopen

TARGET = "x86_64-pc-windows-gnu"
RELEASES = "https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest"


def fetch_mpv(dest):
    request = Request(RELEASES)
    if token := os.environ.pop("MPV_GITHUB_TOKEN", None):
        request.add_unredirected_header("Authorization", f"Bearer {token}")
    with urlopen(request, timeout=30) as response:
        release = json.load(response)
    asset = next(a for a in release["assets"] if re.fullmatch(
        r"mpv-dev-lgpl-x86_64-\d{8}-git-[a-f0-9]+\.7z", a["name"]
    ))
    print("libmpv:", asset["browser_download_url"], asset["digest"], flush=True)
    dest.mkdir(parents=True, exist_ok=True)
    archive = dest / asset["name"]
    if not archive.exists():
        with urlopen(asset["browser_download_url"], timeout=120) as src, archive.open("wb") as out:
            shutil.copyfileobj(src, out)
    with archive.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if "sha256:" + digest != asset["digest"]:
        archive.unlink()
        raise SystemExit("Incorrect libmpv SHA-256. Build stopped.")
    subprocess.run(["7z", "x", "-aoa", str(archive), f"-o{dest}",
                    "libmpv.dll.a", "libmpv-2.dll"], check=True)


def check_player(binary):
    # Wine can resolve this import even when the Windows loader cannot.
    if b"TaskDialogIndirect\0" in binary.read_bytes():
        raise SystemExit("Unexpected TaskDialogIndirect dependency in prosto-player.exe")
    resources = subprocess.check_output(["7z", "l", str(binary)])
    if b"GROUP_ICON" not in resources:
        raise SystemExit("Missing application icon in prosto-player.exe")


def main():
    os.chdir(Path(__file__).resolve().parents[1])
    version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    if "MPV_LIBRARY_DIR" in os.environ:
        mpv = Path(os.environ["MPV_LIBRARY_DIR"]).resolve()
    else:
        mpv = target / "windows-libmpv"
        fetch_mpv(mpv)
    for lib in ("libmpv.dll.a", "libmpv-2.dll"):
        if not (mpv / lib).is_file():
            raise SystemExit(f"Missing library: {mpv / lib}")
    subprocess.run(["cargo", "build", "--release", "--locked", "--target", TARGET],
                   env={**os.environ, "MPV_LIBRARY_DIR": str(mpv)}, check=True)
    binary = target / TARGET / "release" / "prosto-player.exe"
    check_player(binary)
    Path("dist").mkdir(exist_ok=True)
    flag = "/D" if os.name == "nt" else "-D"
    subprocess.run(["makensis", f"{flag}VERSION={version}", f"{flag}BINARY={binary}",
                    f"{flag}MPV={mpv}", "packaging/windows.nsi"], check=True)
    subprocess.run(["7z", "t", f"dist/prosto-player-{version}-windows-x64.exe"], check=True)


if __name__ == "__main__":
    main()
