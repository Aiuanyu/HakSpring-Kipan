#!/usr/bin/env python3
"""Fetch the articles you list in `local/articles.txt`, one every few seconds,
and keep the Hakfa text of each with the lect its byline names.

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
NO_LIST = """\
no article list at {path}

The repository ships no articles and names none: bring your own. Either

  * write the list, an ignored file, and run this again:

      byline: <pattern of the line that names the lect, 四縣 … 詔安>
      start: <the line the Hakfa text comes after>
      stop: <pattern of the first line after the text; may be left out>
      https://…/<id>/        one address a line, `#` starts a comment

  * or skip this step and write each article yourself as {raw}/<id>.txt:

      # lect: 四             one of 四 南 海 大 平 安
      the text, one paragraph a line

See README.md."""


def read_list(path):
    """(rules, addresses) of an article list; raises ValueError when unusable."""
    rules, addresses = {}, []
    for line in path.read_text(encoding="utf-8").splitlines():
        rule = re.match(r"(byline|start|stop):\s*(.*\S)", line)
        if rule:
            rules[rule.group(1)] = rule.group(2)
        elif address := line.split("#")[0].strip():
            addresses.append(address)
    lacking = [key for key in ("byline", "start") if key not in rules]
    if lacking:
        raise ValueError(f"no `{lacking[0]}:` line")
    if not addresses:
        raise ValueError("no address")
    return rules, addresses


def lines_of(page):
    page = re.sub(r"<(script|style)\b.*?</\1>", "", page, flags=re.S)
    page = re.sub(r"<(br|/p|/div|/h\d|/li|/tr)\b[^>]*>", "\n", page)
    page = html.unescape(re.sub(r"<[^>]*>", "", page))
    page = re.sub("[\u200b\u200c\u200d\ufeff\xa0]", "", page)
    return [line.strip() for line in page.split("\n") if line.strip()]


def article(page, rules):
    """(title, byline, lect, Hakfa paragraphs); raises ValueError when unclear."""
    lines = lines_of(page)
    bylines = [line for line in lines if re.match(rules["byline"], line)]
    if not bylines:
        raise ValueError("no byline naming a lect")
    named = {code for name, code in LECTS.items() if name in bylines[0].replace("南四縣", "")}
    if "南四縣" in bylines[0] or "六堆" in bylines[0]:
        named.add("南")
        named.discard("四")
    if len(named) != 1:
        raise ValueError(f"lect not clear: {bylines[0]}")
    if rules["start"] not in lines:
        raise ValueError("no Hakfa text")
    body = []
    for line in lines[lines.index(rules["start"]) + 1:]:
        if "stop" in rules and re.match(rules["stop"], line):
            break
        body.append(line)
    title = re.search(r"<title>(.*?)</title>", page, re.S)
    title = html.unescape(title.group(1)).split(" - ")[0].strip() if title else ""
    return re.sub("[\u200b\ufeff]", "", title), bylines[0], named.pop(), body


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--list", type=Path, help="default: <out>/articles.txt")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--pause", type=float, default=6.0, help="seconds between requests")
    arguments = parser.parse_args()

    raw = arguments.out / "raw"
    listed = arguments.list or arguments.out / "articles.txt"
    if not listed.is_file():
        sys.exit(NO_LIST.format(path=listed, raw=raw))
    try:
        rules, addresses = read_list(listed)
    except ValueError as reason:
        sys.exit(f"{listed}: {reason}; see README.md")
    raw.mkdir(parents=True, exist_ok=True)
    robots = {}
    for url in addresses:
        name = url.rstrip("/").split("/")[-1]
        page_file = raw / f"{name}.html"
        if not page_file.exists():
            host = "/".join(url.split("/")[:3])
            if host not in robots:
                robot = urllib.robotparser.RobotFileParser()
                request = urllib.request.Request(f"{host}/robots.txt", headers={"User-Agent": AGENT})
                with urllib.request.urlopen(request, timeout=30) as answer:
                    robot.parse(answer.read().decode("utf-8", "replace").splitlines())
                robots[host] = robot
                time.sleep(arguments.pause)
            if not robots[host].can_fetch(AGENT, url):
                print(f"{name}: robots.txt forbids it, skipped", file=sys.stderr)
                continue
            request = urllib.request.Request(url, headers={"User-Agent": AGENT})
            with urllib.request.urlopen(request, timeout=30) as answer:
                page_file.write_bytes(answer.read())
            time.sleep(arguments.pause)
        try:
            title, byline, lect, body = article(page_file.read_text(encoding="utf-8"), rules)
        except ValueError as reason:
            print(f"{name}: {reason}, skipped", file=sys.stderr)
            continue
        head = [f"# url: {url}", f"# title: {title}", f"# byline: {byline}", f"# lect: {lect}"]
        (raw / f"{name}.txt").write_text("\n".join(head + body) + "\n", encoding="utf-8")
        print(f"{name}: {byline}, {len(body)} paragraphs, {sum(map(len, body))} characters")


if __name__ == "__main__":
    main()
