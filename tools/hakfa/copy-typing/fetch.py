#!/usr/bin/env python3
"""Fetch the articles of `articles.txt`, one every few seconds, and keep the
Hakfa text of each with the lect its byline names.

Writes `<out>/raw/<id>.txt`: a `# key: value` head, then one paragraph a line.
An article whose lect or Hakfa text is not clear is skipped and named, never
guessed. Honours robots.txt; a page already fetched is not asked for again.
"""

import argparse
import html
import re
import sys
import time
import urllib.request
import urllib.robotparser
from pathlib import Path

HERE = Path(__file__).resolve().parent
DEFAULT_OUT = HERE / "local"
AGENT = "Mozilla/5.0 (compatible; copy-typing-test)"
LECTS = {
    "南四縣": "南", "四縣": "四", "海陸": "海",
    "大埔": "大", "饒平": "平", "詔安": "安",
}
HAKFA_HEADING = "【客文版】"
# The station's own footer starts here.
FOOTER = re.compile(r"^(講客廣播電臺|官網網路收聽|已複製網址|分類：|（?責任編輯)")


def lines_of(page):
    page = re.sub(r"<(script|style)\b.*?</\1>", "", page, flags=re.S)
    page = re.sub(r"<(br|/p|/div|/h\d|/li|/tr)\b[^>]*>", "\n", page)
    page = html.unescape(re.sub(r"<[^>]*>", "", page))
    page = re.sub("[\u200b\u200c\u200d\ufeff\xa0]", "", page)
    return [line.strip() for line in page.split("\n") if line.strip()]


def article(page):
    """(title, byline, lect, Hakfa paragraphs); raises ValueError when unclear."""
    lines = lines_of(page)
    bylines = [line for line in lines if re.match(r"新聞學客語[－\-–—].*腔$", line)]
    if not bylines:
        raise ValueError("no byline naming a lect")
    named = {code for name, code in LECTS.items() if name in bylines[0].replace("南四縣", "")}
    if "南四縣" in bylines[0] or "六堆" in bylines[0]:
        named.add("南")
        named.discard("四")
    if len(named) != 1:
        raise ValueError(f"lect not clear: {bylines[0]}")
    if HAKFA_HEADING not in lines:
        raise ValueError("no Hakfa text")
    body = []
    for line in lines[lines.index(HAKFA_HEADING) + 1:]:
        if FOOTER.match(line):
            break
        body.append(line)
    title = re.search(r"<title>(.*?)</title>", page, re.S)
    title = html.unescape(title.group(1)).split(" - ")[0].strip() if title else ""
    return re.sub("[\u200b\ufeff]", "", title), bylines[0], named.pop(), body


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--list", type=Path, default=HERE / "articles.txt")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--pause", type=float, default=6.0, help="seconds between requests")
    arguments = parser.parse_args()

    raw = arguments.out / "raw"
    raw.mkdir(parents=True, exist_ok=True)
    robots = {}
    for line in arguments.list.read_text(encoding="utf-8").splitlines():
        url = line.split("#")[0].strip()
        if not url:
            continue
        name = url.rstrip("/").split("/")[-1]
        page_file = raw / f"{name}.html"
        if not page_file.exists():
            host = "/".join(url.split("/")[:3])
            if host not in robots:
                rules = urllib.robotparser.RobotFileParser()
                request = urllib.request.Request(f"{host}/robots.txt", headers={"User-Agent": AGENT})
                with urllib.request.urlopen(request, timeout=30) as answer:
                    rules.parse(answer.read().decode("utf-8", "replace").splitlines())
                robots[host] = rules
                time.sleep(arguments.pause)
            if not robots[host].can_fetch(AGENT, url):
                print(f"{name}: robots.txt forbids it, skipped", file=sys.stderr)
                continue
            request = urllib.request.Request(url, headers={"User-Agent": AGENT})
            with urllib.request.urlopen(request, timeout=30) as answer:
                page_file.write_bytes(answer.read())
            time.sleep(arguments.pause)
        try:
            title, byline, lect, body = article(page_file.read_text(encoding="utf-8"))
        except ValueError as reason:
            print(f"{name}: {reason}, skipped", file=sys.stderr)
            continue
        head = [f"# url: {url}", f"# title: {title}", f"# byline: {byline}", f"# lect: {lect}"]
        (raw / f"{name}.txt").write_text("\n".join(head + body) + "\n", encoding="utf-8")
        print(f"{name}: {byline}, {len(body)} paragraphs, {sum(map(len, body))} characters")


if __name__ == "__main__":
    main()
