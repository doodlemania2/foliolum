#!/usr/bin/env python3
"""Scan tracked text files for personal data and obvious secrets (TDP-798, quality standard section 4).

    python3 -I scripts/pii-scan.py              scan every tracked text file
    python3 -I scripts/pii-scan.py --self-test  prove the scan goes red on a planted email and token

Finds email addresses, phone numbers and token-shaped strings. Skips binary files, upstream/ (the
DesignCraft checkout, not ours) and the allowlist itself. A hit that is not in scripts/pii-allowlist.txt
fails the run with file:line. A line carrying the marker 'scan:allow' is skipped; use it for fixtures and
say why in the same comment. Token values are never printed.

gitleaks covers secrets by rule and over history; this scan covers PII and catches what is left in the
working tree. The patterns are assembled from pieces so this file never holds a secret-looking literal.
"""
import os
import re
import subprocess
import sys
import tempfile

ALLOWLIST = "scripts/pii-allowlist.txt"
SKIP_PREFIXES = ("upstream/",)
MARKER = "scan:allow"

DASH = "-----"
SECRETS = [
    ("private-key", re.compile(DASH + r"BEGIN [A-Z ]*PRIV" + "ATE KEY" + DASH)),
    ("aws-key", re.compile(r"\bAK" + r"IA[0-9A-Z]{16}\b")),
    ("github-token", re.compile(r"\bgh[pousr]_[A-Za-z0-9]{36,}")),
    ("slack-token", re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}")),
    ("google-api-key", re.compile(r"\bAI" + r"za[0-9A-Za-z_-]{35}\b")),
    ("sk-key", re.compile(r"\bsk-[A-Za-z0-9_-]{32,}")),
    ("jwt", re.compile(r"\bey" + r"J[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}")),
    (
        "credential-assignment",
        re.compile(
            r"(?i)(api[_-]?key|secret|token|passw(?:or)?d|private[_-]?key)[\"']?\s*[:=]\s*[\"'][A-Za-z0-9/+_=.-]{16,}[\"']"
        ),
    ),
]
EMAIL = re.compile(r"(?<![A-Za-z0-9._%+-])[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
# US-style 10 digit numbers with separators, and +CC international numbers.
PHONE = re.compile(
    r"(?<![0-9A-Za-z.])(?:\+[0-9]{1,3}[ .-]?)?(?:\([0-9]{3}\)[ .-]?|[0-9]{3}[ .-])[0-9]{3}[ .-][0-9]{4}(?![0-9])"
)
INTL_PHONE = re.compile(r"(?<![0-9A-Za-z.])\+[0-9]{1,3}[ .-][0-9]{2,4}[ .-][0-9]{3,4}[ .-][0-9]{3,4}(?![0-9])")


def load_allowlist(text):
    """Return (exact values, domains). Every entry must carry a '# reason'."""
    exact, domains = set(), set()
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        value, sep, reason = line.partition("#")
        if not sep or not reason.strip():
            raise SystemExit("%s:%d: allowlist entry has no '# reason'" % (ALLOWLIST, n))
        value = value.strip().lower()
        (domains if value.startswith("@") else exact).add(value)
    return exact, domains


def allowed(kind, value, allow):
    exact, domains = allow
    v = value.lower()
    if v in exact:
        return True
    return kind == "email" and "@" + v.rsplit("@", 1)[1] in domains


def scan_text(path, text, allow):
    """Yield (path, line number, kind, shown value) for each unallowed hit."""
    for n, line in enumerate(text.splitlines(), 1):
        if MARKER in line:
            continue
        for kind, rx in SECRETS:
            if rx.search(line):
                yield path, n, kind, "(value not shown)"
        for m in EMAIL.finditer(line):
            if not allowed("email", m.group(0), allow):
                yield path, n, "email", m.group(0)
        seen = set()
        for rx in (PHONE, INTL_PHONE):
            for m in rx.finditer(line):
                if m.group(0) not in seen and not allowed("phone", m.group(0), allow):
                    seen.add(m.group(0))
                    yield path, n, "phone", m.group(0)


def read_text(full):
    """Return the file's text, or None for binary or unreadable files."""
    try:
        with open(full, "rb") as fh:
            data = fh.read()
    except OSError:
        return None
    if b"\0" in data[:8192]:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def scan_paths(root, paths, allow):
    hits, scanned = [], 0
    for rel in paths:
        if rel.startswith(SKIP_PREFIXES) or rel == ALLOWLIST:
            continue
        text = read_text(os.path.join(root, rel))
        if text is None:
            continue
        scanned += 1
        hits.extend(scan_text(rel, text, allow))
    return hits, scanned


def tracked(root):
    out = subprocess.run(["git", "-C", root, "ls-files", "-z"], check=True, capture_output=True).stdout
    return [p for p in out.decode("utf-8").split("\0") if p]


def self_test():
    """A green that cannot be red is a failure: plant values and require the scan to catch them."""
    known = "known@" + "example.test"
    allow = load_allowlist(known + "  # self-test entry\n@allowed." + "test  # self-test domain\n")
    planted_email = "someone.real@" + "private-mail.test"
    planted_token = "api_" + "key = \"" + "A" * 24 + "\""
    planted_phone = "call 212-" + "867-5309 now"
    with tempfile.TemporaryDirectory() as root:
        files = {
            "bad.txt": "contact: %s\n%s\n%s\n" % (planted_email, planted_token, planted_phone),
            "ok.txt": known + " and x@allowed." + "test\n",
            "marked.txt": "%s  # %s fixture\n" % (planted_email, MARKER),
            "upstream/skipped.txt": planted_email + "\n",
        }
        for rel, body in files.items():
            os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
            with open(os.path.join(root, rel), "w", encoding="utf-8") as fh:
                fh.write(body)
        with open(os.path.join(root, "blob.bin"), "wb") as fh:
            fh.write(b"\0" + planted_email.encode())
        hits, scanned = scan_paths(root, sorted(list(files) + ["blob.bin"]), allow)
    kinds = sorted((h[0], h[1], h[2]) for h in hits)
    want = [("bad.txt", 1, "email"), ("bad.txt", 2, "credential-assignment"), ("bad.txt", 3, "phone")]
    if kinds != want or scanned != 3:
        print("pii-scan self-test FAILED: hits=%r scanned=%d" % (kinds, scanned), file=sys.stderr)
        return 1
    print("pii-scan self-test ok: planted email, token and phone caught; allowlist, marker, binary and upstream/ skipped")
    return 0


def main(argv):
    if argv == ["--self-test"]:
        return self_test()
    if argv:
        print("usage: pii-scan.py [--self-test]", file=sys.stderr)
        return 2
    root = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True, text=True
    ).stdout.strip()
    with open(os.path.join(root, ALLOWLIST), encoding="utf-8") as fh:
        allow = load_allowlist(fh.read())
    hits, scanned = scan_paths(root, tracked(root), allow)
    if scanned == 0:
        print("pii-scan: scanned zero files; refusing to report green", file=sys.stderr)
        return 1
    for path, n, kind, shown in hits:
        print("%s:%d: %s %s" % (path, n, kind, shown), file=sys.stderr)
    print("pii-scan: %d file(s) scanned, %d finding(s)" % (scanned, len(hits)), file=sys.stderr)
    if hits:
        print(
            "pii-scan: remove the value, add a public one to %s with a reason, or mark a fixture line '%s'."
            % (ALLOWLIST, MARKER),
            file=sys.stderr,
        )
    return 1 if hits else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
