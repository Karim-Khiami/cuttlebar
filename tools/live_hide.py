"""One part of live_test.py: the bar hides while a window is maximized."""

from common import *

before = outside()
main = start(*CLICKABLE, config=PLAIN + 'auto_hide = "full"\n')
bar = user32.FindWindowW(window_class("Input"), None)
dip = user32.GetDpiForWindow(bar) / 96


def hidden():
    """Only a thin line at the edge listens."""
    return len(parts(bar)) == 1 and parts(bar)[0][3] - parts(bar)[0][1] <= 3 * dip


def open_window():
    known = set(windows())
    test = subprocess.Popen([sys.executable, ROOT / "tools/test_window.py"])
    atexit.register(test.kill)
    return test, until(lambda: next(iter(set(windows()) - known), None))


def windows():
    found, window = [], None
    while window := user32.FindWindowExW(None, window, None, "Cuttlebar test window"):
        found.append(window)
    return found


def resize(window, what):
    user32.PostMessageW(window, 0x112, what, 0)  # WM_SYSCOMMAND, as the title bar sends it


user32.FindWindowExW.restype = wintypes.HWND
user32.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
MAXIMIZE, RESTORE, MINIMIZE = 0xF030, 0xF120, 0xF020

time.sleep(1.2)
check("the bar stays while no window is maximized", len(parts(bar)) > 1, parts(bar))
if until(idle, 25):
    first, window = open_window()
    time.sleep(1.2)
    check("a normal window doesn't hide it", len(parts(bar)) > 1)
    apps = parts(bar)[1]
    # Its icon is the last one, and a click brings it to the front.
    click(bar, apps[2] - 28 * dip, (apps[1] + apps[3]) / 2)
    until(lambda: user32.GetForegroundWindow() == window, 2)
    resize(window, MAXIMIZE)
    check("a maximized one does", until(hidden, 4), parts(bar))
    line = parts(bar)[0]
    user32.PostMessageW(bar, 0x200, 0, line[1] << 16 | 900)  # WM_MOUSEMOVE
    check("the lower edge brings it back", until(lambda: len(parts(bar)) > 1, 1), parts(bar))
    check("and it goes again without the pointer", until(hidden, 4), parts(bar))
    second, _ = open_window()
    time.sleep(1.2)
    check("a small window in front changes nothing", hidden(), parts(bar))
    second.kill()
    resize(window, RESTORE)
    check("it is back as soon as the window is small", until(lambda: len(parts(bar)) > 1, 3), parts(bar))
    resize(window, MAXIMIZE)
    check("it hides a second time", until(hidden, 4), parts(bar))
    resize(window, MINIMIZE)
    check("and comes back when the window is minimized", until(lambda: len(parts(bar)) > 1, 3), parts(bar))
    first.kill()
else:
    print("SKIPPED: the maximized window, because somebody uses the PC")
code, text = command("--quit")
check("--quit closes it", code == 0 and main.wait(5) == 0, text)

finish(before)
