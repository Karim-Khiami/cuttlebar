"""One part of live_test.py: a copy of the program replaces itself.

The new version is the same program with a few bytes at its end. It comes from a
folder and is signed with a key that exists only for this test.
"""

import hashlib

from common import *
from sign import offer, sign, signed_text

import common

FEED = DATA.with_name(DATA.name + "-feed")
PROGRAM = DATA.with_name(DATA.name + "-program") / "tidebar.exe"
OLD = EXE.read_bytes()
NEW = OLD + b"the next version"


def publish(version, program, signed=None):
    """Puts an offer into the folder. `signed` is what the signature is really about."""
    size, digest = len(program), hashlib.sha256(program).hexdigest()
    text = signed_text(version, size, digest)
    key, [signature] = sign([signed or text], key="", make=True)
    shutil.rmtree(FEED, ignore_errors=True)
    FEED.mkdir(parents=True)
    (FEED / "tidebar.exe").write_bytes(program)
    (FEED / "key.txt").write_text(key)
    (FEED / "update.toml").write_text(offer(version, size, digest, signature), encoding="utf-8", newline="\n")


def begin(*args):
    """Starts the old version, which looks into the folder at once."""
    PROGRAM.parent.mkdir(parents=True, exist_ok=True)
    if not until(write_program):
        sys.exit("the last copy still runs")
    common.EXE = PROGRAM
    return start("--feed", FEED, *args)


def write_program():
    """The guard of the last copy may still use the file for a moment."""
    try:
        return PROGRAM.write_bytes(OLD)
    except PermissionError:
        return False


def mains():
    return [int(pid) for pid in re.findall(r"main\[(\d+)\] the bar is up", log())]


def finish_copy(name):
    code, text = command("--quit")
    check(f"{name}: the bar closes", code == 0 and "closed" in text, text)


before = outside()

publish("9.9.9", NEW)
main = begin()
check("update: the old bar closes", until(lambda: main.poll() is not None, 15) and main.returncode == 0, main.returncode)
check("update: the new bar stays", until(lambda: "updated to 9.9.9" in log(), 25))
check("update: the file is the new one", PROGRAM.read_bytes() == NEW)
check("update: a second bar came up", len(mains()) == 2 and alive(mains()[-1]))
finish_copy("update")

publish("9.9.9", NEW)
main = begin("--fault", "update")
check("bad version: the old one comes back", until(lambda: "the old version is back" in log(), 40))
check("bad version: the file is the old one", PROGRAM.read_bytes() == OLD)
check("bad version: three bars came up", len(mains()) == 3 and alive(mains()[-1]), len(mains()))
check("bad version: it is remembered", (DATA / "update/refused.txt").read_text() == "9.9.9")
finish_copy("bad version")

for name, version, program, signed in [
    ("another key or text", "9.9.9", NEW, "tidebar 9.9.9 1 " + "0" * 64),
    ("an old version", "0.0.1", NEW, None),
]:
    publish(version, program, signed)
    main = begin()
    time.sleep(2.5)
    check(f"{name}: nothing is installed", main.poll() is None and PROGRAM.read_bytes() == OLD and not (DATA / "update/tidebar.exe").exists())
    if signed:
        check(f"{name}: the log says why", "isn't signed with the right key" in log())
    finish_copy(name)

publish("9.9.9", NEW)
(FEED / "tidebar.exe").write_bytes(NEW[:-1] + b"?")
main = begin()
time.sleep(2.5)
check("a changed file: nothing is installed", main.poll() is None and "isn't the one that was signed" in log())
finish_copy("a changed file")

common.EXE = EXE
shutil.rmtree(FEED, ignore_errors=True)
until(lambda: shutil.rmtree(PROGRAM.parent, ignore_errors=True) or not PROGRAM.exists())
finish(before)
