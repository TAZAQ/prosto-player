"""Check the generated GitHub Pages site against the release manifest."""

from html.parser import HTMLParser
import json
from pathlib import Path
import sys
import xml.etree.ElementTree as ET


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = set()
        self.ids = set()
        self.json = ""
        self.in_json = False

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            assert attrs["id"] not in self.ids, attrs["id"]
            self.ids.add(attrs["id"])
        if tag == "script":
            assert attrs.get("type") == "application/ld+json"
            self.in_json = True
        if tag == "link" and attrs.get("rel") == "canonical":
            self.canonical = attrs["href"]
        if tag == "img":
            assert "alt" in attrs and (attrs["alt"] or attrs["src"] == "icon.png")
        for key in ("href", "src"):
            if key in attrs:
                self.links.add(attrs[key])

    def handle_data(self, data):
        if self.in_json:
            self.json += data

    def handle_endtag(self, tag):
        if tag == "script":
            self.in_json = False


root = Path(sys.argv[1])
version = sys.argv[2]
html = (root / "index.html").read_text()
assert "@VERSION@" not in html and "noindex" not in html
page = Page()
page.feed(html)
app = json.loads(page.json)
assert app["softwareVersion"] == version
assert app["url"] == page.canonical == "https://tazaq.github.io/prosto-player/"
assert ET.parse(root / "sitemap.xml").findtext(".//{*}loc") == page.canonical
assert (root / app["screenshot"].removeprefix(page.canonical)).is_file()
for url in page.links:
    if url.startswith("#"):
        assert url[1:] in page.ids, url
    elif not url.startswith("https://") and url != "./":
        assert (root / url).is_file(), url
release = "https://github.com/TAZAQ/prosto-player/releases/download/"
files = {line.split()[1] for line in (root / "SHA256SUMS").read_text().splitlines()}
assert {url for url in page.links if url.startswith(release)} == {
    f"{release}v{version}/{name}" for name in files
}
print("Site metadata, local links and release downloads OK")
