#!/usr/bin/env python3
"""Build USER_GUIDE.pdf from USER_GUIDE.md.

Needs Python 3.10+, the `markdown` package and Chrome or Edge for headless
printing. Paths are resolved relative to the repository root, so the script
can be run from any directory:

    python tools/build-guide.py
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUIDE_MD = ROOT / "USER_GUIDE.md"
DEFAULT_PDF = ROOT / "USER_GUIDE.pdf"

CSS = r"""
@page {
  size: A4;
  margin: 18.4mm 15mm 17.5mm 15mm;
  @bottom-center {
    content: counter(page) " из " counter(pages);
    font-family: "Segoe UI", sans-serif;
    font-size: 9pt;
    color: #665f80;
  }
}
* { box-sizing: border-box; }
html { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
body {
  font-family: "Segoe UI", "Segoe UI Variable", Arial, sans-serif;
  font-size: 10.5pt;
  line-height: 1.43;
  color: #1a1a1a;
  margin: 0;
}
h1 {
  font-size: 24pt;
  line-height: 1.2;
  color: #312e81;
  margin: 0 0 10pt 0;
  font-weight: 700;
}
h2 {
  font-size: 16pt;
  line-height: 1.25;
  color: #312e81;
  margin: 0 0 10pt 0;
  padding-bottom: 7pt;
  border-bottom: 1.5pt solid #6366f1;
  font-weight: 700;
  break-before: page;
  break-after: avoid;
}
h2:first-of-type { break-before: auto; }
h3 {
  font-size: 13pt;
  line-height: 1.3;
  color: #1f2937;
  margin: 17pt 0 6pt 0;
  font-weight: 700;
  break-after: avoid;
}
h4 {
  font-size: 11pt;
  line-height: 1.35;
  color: #374151;
  margin: 12pt 0 5pt 0;
  font-weight: 700;
  break-after: avoid;
}
p { margin: 5pt 0 8pt 0; orphans: 2; widows: 2; }
.toc + p { break-after: avoid; margin-bottom: 2pt; }
.toc + p + ul { break-inside: avoid; }
strong { font-weight: 700; }
a { color: #4338ca; text-decoration: none; }
ul, ol { margin: 5pt 0 8pt 0; padding-left: 22pt; }
li { margin: 1.5pt 0; padding-left: 1pt; }
li > p { margin: 3pt 0 5pt 0; }
li > ul, li > ol { margin: 2pt 0 4pt 0; }
ul { list-style-type: disc; }
ul ul { list-style-type: circle; }
ul ul ul { list-style-type: square; }
code {
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 9.5pt;
  background: #f2f1fb;
  padding: 1pt 2.6pt;
  border-radius: 2pt;
  color: #1f1b3a;
}
pre {
  background: #f6f5fc;
  padding: 7pt 9pt;
  margin: 7pt 0 11pt 0;
  border-radius: 3pt;
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 9pt;
  line-height: 1.45;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  break-inside: avoid;
}
pre code { background: transparent; padding: 0; font-size: 9pt; border-radius: 0; }
blockquote {
  margin: 10pt 0 12pt 0;
  padding: 8pt 12pt;
  background: #f1f0ff;
  border-left: 3.6pt solid #6366f1;
  break-inside: avoid;
}
blockquote p { margin: 0; }
table {
  width: 100%;
  border-collapse: collapse;
  margin: 5pt 0 11pt 0;
  font-size: 9.5pt;
  line-height: 1.4;
}
th, td {
  border: 0.8pt solid #c9c5df;
  padding: 4.5pt 6pt;
  text-align: left;
  vertical-align: top;
}
th { background: #ebe9ff; color: #1e1b4b; font-weight: 700; }
thead { display: table-header-group; }
tr { break-inside: avoid; }
img {
  display: block;
  max-width: 100%;
  height: auto;
  margin: 8pt auto 9pt auto;
  border-radius: 6pt;
  box-shadow: 0 2pt 7pt rgba(49, 46, 129, 0.22);
  break-inside: avoid;
}
img[src$="08-light-theme.png"] { width: 92%; }
.toc {
  margin: 0 0 12pt 0;
  padding: 10pt 14pt 10pt 14pt;
  background: #f7f6ff;
  border: 0.8pt solid #dcd8f5;
  border-radius: 4pt;
  break-inside: avoid;
}
.toc-title {
  font-size: 13pt;
  line-height: 1.3;
  font-weight: 700;
  color: #312e81;
  margin: 0 0 5pt 0;
}
.toc ul { list-style: none; margin: 0; padding: 0; }
.toc > ul > li { margin: 3.8pt 0; font-size: 10.5pt; line-height: 1.35; }
.toc ul ul { margin-left: 12pt; }
.toc ul ul li { margin: 3.8pt 0; font-size: 10.5pt; line-height: 1.35; }
.toc ul ul ul { margin-left: 12pt; }
.toc a { color: #4338ca; text-decoration: none; }
"""


class ImageCollector(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.sources: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag == "img":
            for name, value in attrs:
                if name == "src" and value:
                    self.sources.append(value)


def build_html(root: Path, md_path: Path) -> str:
    try:
        import markdown
    except ImportError:
        raise SystemExit(
            "Не найден пакет markdown. Установите зависимости: "
            "python -m pip install -r tools/requirements-guide.txt"
        ) from None

    text = md_path.read_text(encoding="utf-8")
    md = markdown.Markdown(
        extensions=["tables", "fenced_code", "toc", "sane_lists"],
        extension_configs={"toc": {"toc_depth": "2-4", "permalink": False}},
    )
    body = md.convert(text)

    toc = md.toc.strip()
    if toc.startswith('<div class="toc">'):
        toc = toc[len('<div class="toc">') :].lstrip("\n")
    if toc.rstrip().endswith("</div>"):
        toc = toc.rstrip()[: -len("</div>")].rstrip()
    if not toc:
        raise SystemExit("Не удалось построить оглавление: в USER_GUIDE.md нет разделов.")

    toc_html = f'<nav class="toc"><div class="toc-title">Содержание</div>{toc}</nav>'
    if "</h1>" in body:
        body = body.replace("</h1>", "</h1>\n" + toc_html, 1)
    else:
        body = toc_html + body

    heading_ids = re.findall(r'<h[234] id="([^"]+)"', body)
    toc_links = re.findall(r'<a href="#([^"]+)"', toc)
    if (
        len(heading_ids) != len(toc_links)
        or len(set(heading_ids)) != len(heading_ids)
        or set(heading_ids) != set(toc_links)
    ):
        raise SystemExit(
            "Ошибка оглавления: якоря разделов и ссылки содержания не совпадают."
        )

    images = ImageCollector()
    images.feed(body)
    for source in images.sources:
        if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", source) or source.startswith("//"):
            continue
        if not (root / source).is_file():
            raise SystemExit(f"Не найдено изображение: {source}")

    base_href = root.as_uri().rstrip("/") + "/"
    return f"""<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8">
<base href="{base_href}">
<title>MyKeySwitch — инструкция по использованию</title>
<style>{CSS}</style>
</head>
<body>
{body}
</body>
</html>
"""


def browser_candidates() -> list[Path]:
    candidates: list[Path] = []
    if os.name == "nt":
        for env_name in ("PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"):
            root = os.environ.get(env_name)
            if not root:
                continue
            base = Path(root)
            candidates.extend(
                [
                    base / "Google/Chrome/Application/chrome.exe",
                    base / "Microsoft/Edge/Application/msedge.exe",
                ]
            )
    else:
        candidates.extend(
            [
                Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
                Path("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
            ]
        )
    for name in (
        "chrome",
        "chrome.exe",
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "msedge",
        "msedge.exe",
        "microsoft-edge",
    ):
        found = shutil.which(name)
        if found:
            candidates.append(Path(found))
    return candidates


def find_browser(explicit: str | None) -> Path:
    if explicit:
        candidate = Path(explicit).expanduser()
        if candidate.is_file():
            return candidate.resolve()
        found = shutil.which(explicit)
        if found:
            return Path(found).resolve()
        raise SystemExit(f"Ошибка: браузер не найден: {explicit}")

    for candidate in browser_candidates():
        if candidate.is_file():
            return candidate.resolve()
    raise SystemExit(
        "Ошибка: не найден Chrome или Edge. Укажите путь к браузеру: "
        "python tools/build-guide.py --browser \"C:\\путь\\к\\chrome.exe\""
    )


def print_pdf(browser: Path, html_path: Path, pdf_path: Path, profile_dir: Path) -> None:
    command = [
        str(browser),
        "--headless=new",
        "--disable-gpu",
        "--no-pdf-header-footer",
        f"--user-data-dir={profile_dir}",
        f"--print-to-pdf={pdf_path}",
        html_path.as_uri(),
    ]
    try:
        result = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=180,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Ошибка запуска браузера {browser}: {error}") from None
    if result.returncode != 0 or not pdf_path.is_file():
        details = (result.stderr or result.stdout or "").strip()
        if details:
            details = f"\n{details}"
        raise SystemExit(
            f"Ошибка: браузер не смог напечатать PDF (код {result.returncode}).{details}"
        )


def configure_output() -> None:
    """Print Russian text safely when stdout/stderr are redirected on Windows."""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, ValueError):
            pass


def main() -> None:
    configure_output()
    parser = argparse.ArgumentParser(
        description="Собрать USER_GUIDE.pdf из USER_GUIDE.md и изображений."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_PDF,
        help="куда сохранить PDF (по умолчанию USER_GUIDE.pdf в корне репозитория)",
    )
    parser.add_argument(
        "--browser",
        help="путь к chrome.exe или msedge.exe (по умолчанию ищется автоматически)",
    )
    args = parser.parse_args()

    browser = find_browser(args.browser)
    html_doc = build_html(ROOT, GUIDE_MD)
    output = args.output.expanduser().resolve()

    with tempfile.TemporaryDirectory(prefix="mykeyswitch-guide-") as temp:
        temp_dir = Path(temp)
        html_path = temp_dir / "guide.html"
        pdf_path = temp_dir / "guide.pdf"
        profile_dir = temp_dir / "browser-profile"
        html_path.write_text(html_doc, encoding="utf-8")
        print_pdf(browser, html_path, pdf_path, profile_dir)

        data = pdf_path.read_bytes()
        if (
            len(data) < 10_000
            or not data.startswith(b"%PDF-")
            or not data.rstrip().endswith(b"%%EOF")
        ):
            raise SystemExit("Ошибка: браузер создал повреждённый или пустой PDF.")

    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(data)
    print(f"Готово: {output} ({len(data)} байт, браузер {browser.name})")
    if output == DEFAULT_PDF.resolve():
        print(
            "USER_GUIDE.pdf встраивается в MyKeySwitch.exe: пересоберите приложение "
            "(cargo build --release) или установщик (tools\\build-installer.ps1)."
        )


if __name__ == "__main__":
    main()
