"""What the two tests of updates share: a folder with an offer, a copy of the program
that looks into it, and the notice.

The new version is the same program with a few bytes at its end. It is signed
with a key that exists only for the test.
"""

import hashlib

from common import *
from sign import offer, sign, signed_text

import common

FEED = DATA.with_name(DATA.name + "-feed")
PROGRAM = DATA.with_name(DATA.name + "-program") / "cuttlebar.exe"
OLD = EXE.read_bytes()
NEW = OLD + b"the next version"


def publish(version, program, signed=None, app="cuttlebar"):
    """Puts an offer into the folder. `signed` is what the signature is really about."""
    size, digest = len(program), hashlib.sha256(program).hexdigest()
    text = signed_text(version, size, digest, app)
    key, [signature] = sign([signed or text], key="", make=True)
    shutil.rmtree(FEED, ignore_errors=True)
    FEED.mkdir(parents=True)
    (FEED / f"{app}.exe").write_bytes(program)
    (FEED / "key.txt").write_text(key)
    (FEED / "update.toml").write_text(offer(version, size, digest, signature), encoding="utf-8", newline="\n")


def begin(*args, program=PROGRAM, content=OLD):
    """Starts the old version, which looks into the folder at once. Its bar shows no
    app of the user, because this test clicks on it."""
    program.parent.mkdir(parents=True, exist_ok=True)
    if not until(lambda: write_program(program, content)):
        sys.exit("the last copy still runs")
    common.EXE = program
    return start("--feed", FEED, *CLICKABLE, *args)


def write_program(program, content):
    """The guard of the last copy may still use the file for a moment."""
    try:
        return program.write_bytes(content)
    except PermissionError:
        return False


def notice():
    """The corner of the notice on the test bar, and the size of a dip there."""
    bar = user32.FindWindowW(window_class("Input"), None)
    if not bar:
        return None
    dip = user32.GetDpiForWindow(bar) / 96
    size = lambda p: (round((p[2] - p[0]) / dip), round((p[3] - p[1]) / dip))
    found = [p for p in parts(bar) if size(p) == (440, 148)]
    return (bar, found[0], dip) if found else None


def answer(yes):
    bar, (left, top, *_), dip = notice()
    click(bar, left + (322 if yes else 118) * dip, top + 112 * dip)


def mains():
    return [int(pid) for pid in re.findall(r"main\[(\d+)\] the bar is up", log())]


def finish_copy(name):
    code, text = command("--quit")
    check(f"{name}: the bar closes", code == 0 and "closed" in text, text)


def clean_up():
    common.EXE = EXE
    shutil.rmtree(FEED, ignore_errors=True)
    until(lambda: shutil.rmtree(PROGRAM.parent, ignore_errors=True) or not PROGRAM.parent.exists())
