"""One part of live_test.py: new versions that are bad, or not from the right hand."""

from feed import *

before = outside()

publish("9.9.9", NEW)
main = begin("--fault", "update")
until(notice, 5)
answer(yes=True)
check("bad version: the old one comes back", until(lambda: "the old version is back" in log(), 40))
check("bad version: the file is the old one", PROGRAM.read_bytes() == OLD)
check("bad version: three bars came up", len(mains()) == 3 and alive(mains()[-1]), len(mains()))
check("bad version: it is remembered", (DATA / "update/refused.txt").read_text() == "9.9.9")
finish_copy("bad version")

for name, version, program, signed in [
    ("another key or text", "9.9.9", NEW, "cuttlebar 9.9.9 1 " + "0" * 64),
    ("an old version", "0.0.1", NEW, None),
]:
    publish(version, program, signed)
    main = begin()
    time.sleep(2.5)
    check(f"{name}: there is no notice", main.poll() is None and notice() is None and PROGRAM.read_bytes() == OLD and not (DATA / "update/cuttlebar.exe").exists())
    if signed:
        check(f"{name}: the log says why", "isn't signed with the right key" in log())
    finish_copy(name)

publish("9.9.9", NEW)
(FEED / "cuttlebar.exe").write_bytes(NEW[:-1] + b"?")
main = begin()
time.sleep(2.5)
check("a changed file: there is no notice", main.poll() is None and notice() is None and "isn't the one that was signed" in log())
finish_copy("a changed file")

clean_up()
finish(before)
