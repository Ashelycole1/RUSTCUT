"""Change the website's address everywhere it is written.

    python set-domain.py https://rustcut.example     rewrite it
    python set-domain.py --check                     show it, fail if the files disagree
    python set-domain.py --check https://x.example   also fail unless it is this address

Touches index.html, robots.txt and sitemap.xml next to this script, nothing else.
"""
import argparse
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ORIGIN = r"https?://[A-Za-z0-9.-]+(?::\d+)?"
# Only the tags that hold the site's own address, so links to other sites are left alone.
PLACES = {
    "index.html": [
        rf'(<link rel="canonical" href="){ORIGIN}',
        rf'(<meta property="og:url" content="){ORIGIN}',
        rf'(<meta property="og:image" content="){ORIGIN}',
        # The line people paste into their agent: shown once, copied once.
        rf'(<code>Read ){ORIGIN}(?=/agent\.txt)',
        rf'(data-copy="Read ){ORIGIN}(?=/agent\.txt)',
    ],
    "robots.txt": [rf"(?m)(^Sitemap: ){ORIGIN}"],
    "sitemap.xml": [rf"(<loc>){ORIGIN}"],
}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("origin", nargs="?", help="new address, such as https://rustcut.example")
    ap.add_argument("--check", action="store_true", help="change nothing, only report")
    a = ap.parse_args()
    new = a.origin.rstrip("/") if a.origin else None
    if new and not re.fullmatch(ORIGIN, new):
        ap.error("give only the address, such as https://rustcut.example, with no path")
    if not new and not a.check:
        ap.error("give the new address, or use --check")

    found, bad, writes = set(), False, []
    for name, patterns in PLACES.items():
        path = HERE / name
        text = path.read_bytes().decode("utf-8")
        for pat in patterns:
            hits = list(re.finditer(pat, text))
            if not hits:
                print(f"{name}: expected address is missing ({pat.split('(', 1)[-1].split(')')[0]})")
                bad = True
            for m in hits:
                old = m.group(0)[len(m.group(1)):]
                found.add(old)
                print(f"{name}: {old}" + ("" if a.check or old == new else f" -> {new}"))
            if not a.check:
                text = re.sub(pat, lambda m: m.group(1) + new, text)
        writes.append((path, text))
    if bad:
        print("Nothing was changed.")
        return 1
    if a.check:
        if len(found) != 1 or (new and found != {new}):
            print("Addresses do not match.")
            return 1
        print("All addresses match.")
        return 0
    for path, text in writes:
        path.write_bytes(text.encode("utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
