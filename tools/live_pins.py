"""One part of live_test.py: the order of the pins, and pins with a command.

The pins belong to this test. Each one starts pythonw.exe, which only writes down
with which words it was started. The mouse stays where it is.
"""

from common import *

SAID = DATA / "said.txt"
WRITE = DATA / "write.py"
NAMES = ["One", "Two", "Three"]


def pin(name, icon):
    # A place for the words, and a profile with a space in it, as a browser has.
    args = f'"{WRITE}" "{SAID}" --profile-directory="{name} 1"'
    return f"""[[pin]]
name = "{name}"
open = '{Path(sys.executable).with_name("pythonw.exe")}'
args = '{args}'
app_id = "Cuttlebar.Test.{name}"
exe = 'C:\\nothing here\\{name}.exe'
icon = 'C:\\Windows\\System32\\shell32.dll,{icon}'
"""


def order():
    return re.findall(r'^name = "(.*)"', (DATA / "pins.toml").read_text(encoding="utf-8"), re.M)


def said():
    return SAID.read_text(encoding="utf-8").splitlines() if SAID.exists() else []


def message(number, x, held=1):
    user32.PostMessageW(bar, number, held, int(middle) << 16 | int(x))


def pull(start, *way, end=0x202):
    """Presses on an icon, moves along and lets go, with pauses like a hand."""
    message(0x201, start)
    for x in way:
        time.sleep(0.05)
        message(0x200, x)
    time.sleep(0.05)
    if end:
        message(end, way[-1], 0)


before = outside()
main = start(*CLICKABLE, pins="".join(pin(*p) for p in zip(NAMES, (3, 15, 43))))
WRITE.write_text("import sys\nopen(sys.argv[1], 'a', encoding='utf-8').write(' '.join(sys.argv[2:]) + '\\n')\n", encoding="utf-8")
bar = user32.FindWindowW(window_class("Input"), None)
owner = wintypes.DWORD()
user32.GetWindowThreadProcessId(bar, ctypes.byref(owner))
if owner.value != main.pid:
    main.kill()
    sys.exit("this window belongs to another copy, so nothing gets clicked")
time.sleep(1)
dip = user32.GetDpiForWindow(bar) / 96
slot = 48 * dip
_, (left, top, right, bottom), *_ = parts(bar)
middle = (top + bottom) // 2
check("the three pins are on the bar", round((right - left) / slot) == 3 and order() == NAMES, order())
if round((right - left) / slot) != 3:
    main.kill()
    sys.exit("something else is on the bar, so nothing gets clicked")
edge = (right - left - 3 * slot) / 2
icons = [left + edge + slot * (n + 0.5) for n in range(3)]
front = user32.GetForegroundWindow()

pull(icons[0], icons[0] + 20, icons[1], icons[2] + 5)
check("a pulled icon goes to the other end", until(lambda: order() == ["Two", "Three", "One"], 3), order())
pull(icons[2], icons[2] - 20, icons[1])
check("and one place back", until(lambda: order() == ["Two", "One", "Three"], 3), order())
pull(icons[0], icons[0] + 20, icons[0] - 400)
time.sleep(0.4)
check("the first one can't go further left", order() == ["Two", "One", "Three"], order())
pull(icons[2], icons[2] - 20, icons[0] - 3, end=None)
time.sleep(0.3)  # A sent message would overtake the others.
user32.SendMessageW(bar, 0x215, 0, None)  # WM_CAPTURECHANGED
check("it stays where it is if another window takes the mouse", until(lambda: order() == ["Three", "Two", "One"], 3), order())
message(0x202, icons[0], 0)
time.sleep(0.8)
check("no pull was a click", said() == [], said())

click(bar, icons[2], middle)
check("a click starts the pin with its command", until(lambda: said() == ["--profile-directory=One 1"], 8), said())
pull(icons[1], icons[1] + 3)
check("a hand that trembles still clicks", until(lambda: said()[1:] == ["--profile-directory=Two 1"], 8), said())
check("the focus never moved", user32.GetForegroundWindow() == front)

# With the real pointer, which also leaves the bar on the way.
if until(idle, 25):
    old = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(old))
    x = int(icons[0])
    user32.SetCursorPos(x, middle)
    time.sleep(0.05)
    # Never press the button on anything but this test's own window.
    if user32.WindowFromPoint(wintypes.POINT(x, middle)) == bar:
        user32.mouse_event(2, 0, 0, 0, 0)  # The left button goes down.
        for step in range(1, 11):
            user32.SetCursorPos(x + int((icons[2] - x) * step / 10), middle - 12 * step)
            time.sleep(0.02)
        user32.mouse_event(4, 0, 0, 0, 0)
        check("the real mouse pulls an icon, also from above the bar", until(lambda: order() == ["Two", "One", "Three"], 3), order())
        time.sleep(0.8)
        check("and that is no click either", len(said()) == 2, said())
    else:
        print("SKIPPED: the real mouse, because another window is above the bar")
    user32.SetCursorPos(old.x, old.y)
else:
    print("SKIPPED: the real mouse, because somebody uses the PC")
check("nothing went wrong on the way", "didn't start" not in log() and "starting" not in log().lower().split("the bar is up")[-1])
code, text = command("--quit")
check("--quit closes it", code == 0 and main.wait(5) == 0, text)

finish(before)
