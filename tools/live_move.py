"""One part of live_test.py: a bar with the former name, Tidebar, becomes this one.

It needs the last build with that name in test-data/former/tidebar.exe.
"""

from feed import *

FORMER = ROOT / "test-data/former/tidebar.exe"
if not FORMER.exists():
    print("skipped: there is no test-data/former/tidebar.exe")
    sys.exit()
FORMER_BYTES = FORMER.read_bytes()
TIDEBAR = PROGRAM.with_name("tidebar.exe")
before = outside()


def begin_former(*args):
    common.APP = "Tidebar"
    return begin(*args, program=TIDEBAR, content=FORMER_BYTES)


publish("9.9.9", OLD, app="tidebar")
main = begin_former("--fault", "update")
check("moving fails: the notice comes up", until(notice, 5) is not None)
answer(yes=True)
check("moving fails: the old one comes back", until(lambda: "Tidebar is back" in log(), 40))
check("moving fails: the old file stays", TIDEBAR.read_bytes() == FORMER_BYTES and not PROGRAM.exists())
check("moving fails: three bars came up", len(mains()) == 3 and alive(mains()[-1]), len(mains()))
check("moving fails: the old one doesn't offer it again", (DATA / "update/refused.txt").read_text() == "9.9.9")
finish_copy("moving fails")

main = begin_former()
until(notice, 5)
pins, settings = (DATA / "pins.toml").read_text(), (DATA / "config.toml").read_text()
answer(yes=True)
check("moving: the old bar closes", until(lambda: main.poll() is not None, 15) and main.returncode == 0, main.returncode)
check("moving: the new bar stays", until(lambda: "updated to 9.9.9" in log(), 25))
common.APP, common.EXE = "Cuttlebar", PROGRAM
check("moving: it has the new name", PROGRAM.read_bytes() == OLD and user32.FindWindowW(window_class("Input"), None))
check("moving: the old program is gone", not TIDEBAR.exists())
check("moving: settings and pins are the same", (DATA / "pins.toml").read_text() == pins and (DATA / "config.toml").read_text() == settings)
finish_copy("moving")

clean_up()
finish(before)
