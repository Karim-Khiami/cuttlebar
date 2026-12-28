"""One part of live_test.py: every way to die, and what the guard does then.

Ends only processes that it started itself.
"""

from common import *


def guard_reports(name, main, code):
    guard = guard_pid()
    text = until(lambda: "would restore now" in log() and log())
    check(f"{name}: the guard sees code {code} and would restore", bool(text) and f"code {code}:" in text)
    check(f"{name}: the guard ends after its work", until(lambda: not alive(guard)))
    check(f"{name}: no state is left behind", not (DATA / "practice.toml").exists())


before = outside()
# Every way to die.
main = start("--fault", "panic")
check("panic: exit code 101", main.wait(8) == 101)
guard_reports("panic", main, "0x65")
check("panic: the reason is in the log", "PANIC" in log() and "main_process.rs" in log())

main = start("--fault", "crash")
check("crash: exit code of an access violation", main.wait(8) == 0xC0000005)
guard_reports("crash", main, "0xc0000005")
crash = (DATA / "logs/crash.txt").read_text()
check("crash: the reason is in crash.txt", "CRASH: code 0xC0000005" in crash, crash.strip())
calls = crash.partition("calls:")[2].splitlines()[:1]
check("crash: crash.txt has the calls that led there", calls and calls[0].count("0x") >= 3, crash.strip())

for name, flags in [("killed", ["/F"]), ("killed with its tree", ["/F", "/T"])]:
    main = start()
    guard = guard_pid()
    done = subprocess.run(["taskkill", *flags, "/PID", str(main.pid)], capture_output=True, text=True)
    check(f"{name}: taskkill worked", done.returncode == 0 and main.wait(5) is not None)
    check(f"{name}: taskkill did not reach the guard", str(guard) not in done.stdout)
    guard_reports(name, main, "0x1")

main = start("--fault", "freeze")
time.sleep(1.5)
code, text = command("--quit")
check("frozen: --quit says so instead of waiting forever", code == 1 and "--restore" in text, text)
main.kill()
main.wait(5)
guard_reports("frozen, then killed", main, "0x1")

# The guard dies instead.
main = start()
for turn in range(1, 5):
    guard = guard_pid()
    subprocess.run(["taskkill", "/F", "/PID", str(guard)], capture_output=True)
    if turn <= 3:
        fresh = until(lambda: guard_pid() != guard and alive(guard_pid()))
        check(f"a killed guard is replaced ({turn})", fresh and main.poll() is None)
check("after the fourth time the app closes itself", until(lambda: main.poll() is not None) and main.returncode == 0)
check("and leaves no state behind", not (DATA / "practice.toml").exists())

print("guard tied to this terminal:", set(re.findall(r"tied=(\w+)", log())), "| refusals noted:", re.findall(r"would refuse: (.*)", log())[:2])
finish(before)
