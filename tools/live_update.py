"""One part of live_test.py: a copy of the program replaces itself after a click."""

from feed import *

before = outside()

publish("9.9.9", NEW)
main = begin()
check("update: a notice comes up", until(notice, 5) is not None)
time.sleep(1.5)
check("update: nothing happens before a click", main.poll() is None and PROGRAM.read_bytes() == OLD)
answer(yes=False)
check("later: the notice goes away", until(lambda: notice() is None, 2))
time.sleep(1.5)
check("later: the old version stays", main.poll() is None and PROGRAM.read_bytes() == OLD)
finish_copy("later")

main = begin()
until(notice, 5)
(DATA / "update/cuttlebar.exe").unlink()  # Like a virus scanner would do it.
answer(yes=True)
check("the new file is gone: the log says why", until(lambda: "isn't the one that was signed any more" in log(), 3))
check("the new file is gone: another notice says so", until(notice, 2) is not None and main.poll() is None)
answer(yes=False)
check("the new file is gone: and it can be closed", until(lambda: notice() is None, 2))
finish_copy("the new file is gone")

main = begin()
until(notice, 5)
answer(yes=True)
check("update: the old bar closes", until(lambda: main.poll() is not None, 15) and main.returncode == 0, main.returncode)
check("update: the new bar stays", until(lambda: "updated to 9.9.9" in log(), 25))
check("update: the file is the new one", PROGRAM.read_bytes() == NEW)
check("update: a second bar came up", len(mains()) == 2 and alive(mains()[-1]))
finish_copy("update")

clean_up()
finish(before)
