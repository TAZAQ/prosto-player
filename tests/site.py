"""Check the generated GitHub Pages site against the release manifest."""

from html.parser import HTMLParser
import json
from pathlib import Path
import sys
from urllib.parse import urljoin
import xml.etree.ElementTree as ET


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = set()
        self.alternates = {}
        self.languages = {}
        self.ids = set()
        self.json = ""
        self.in_json = False

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "html":
            self.lang = attrs["lang"]
        if tag == "link" and attrs.get("rel") == "alternate":
            self.alternates[attrs["hreflang"]] = attrs["href"]
        if tag == "a" and "hreflang" in attrs:
            self.languages[attrs["hreflang"]] = urljoin(self.canonical, attrs["href"])
            assert (attrs.get("aria-current") == "page") == (attrs["hreflang"] == self.lang)
        if "id" in attrs:
            assert attrs["id"] not in self.ids, attrs["id"]
            self.ids.add(attrs["id"])
        if tag == "script":
            assert attrs.get("type") == "application/ld+json"
            self.in_json = True
        if tag == "link" and attrs.get("rel") == "canonical":
            self.canonical = attrs["href"]
        if tag == "img":
            assert "alt" in attrs and (attrs["alt"] or Path(attrs["src"]).name == "icon.png")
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
base = "https://tazaq.github.io/prosto-player/"
pages = {"en": base, "ru": base + "ru/"}
assert {loc.text for loc in ET.parse(root / "sitemap.xml").iterfind(".//{*}loc")} == set(pages.values())
release = "https://github.com/TAZAQ/prosto-player/releases/download/"
files = {line.split()[1] for line in (root / "SHA256SUMS").read_text().splitlines()}
for lang, canonical in pages.items():
    folder = root / canonical.removeprefix(base)
    html = (folder / "index.html").read_text()
    assert "@VERSION@" not in html and "noindex" not in html
    page = Page()
    page.feed(html)
    app = json.loads(page.json)
    assert app["softwareVersion"] == version
    assert page.lang == lang and app["url"] == page.canonical == canonical
    assert page.alternates == {**pages, "x-default": base}
    assert page.languages == pages
    assert (root / app["screenshot"].removeprefix(base)).is_file()
    for url in page.links:
        if url.startswith("#"):
            assert url[1:] in page.ids, url
        elif not url.startswith("https://"):
            path = folder / url
            assert (path / "index.html" if url.endswith("/") else path).is_file(), path
    assert {url for url in page.links if url.startswith(release)} == {
        f"{release}v{version}/{name}" for name in files
    }
    print(lang, "site metadata, language switcher, local links and release downloads OK")
