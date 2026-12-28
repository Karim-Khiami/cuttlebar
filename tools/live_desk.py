"""One part of live_test.py: the strip at the top, the widgets, the note and the round buttons."""

from common import *

before = outside()
# The strip at the top, the widgets, the note and the round buttons.
main = start(*CLICKABLE, config="title_buttons = true\n")
bar = user32.FindWindowW(window_class("Input"), None)
# The widgets come a moment after the bar.
desk = until(lambda: user32.FindWindowW(window_class("Desk"), None))
keys = user32.FindWindowW(window_class("Keys"), None)
width = user32.GetSystemMetrics(0)
time.sleep(1)


dip = user32.GetDpiForWindow(bar) / 96
slot = 48 * dip
# The islands are higher than the corner of the note.
bottom = max(p[3] for p in parts(bar))
top = min(p[1] for p in parts(bar) if p[1] > bottom - 100 * dip and p[3] - p[1] > 40 * dip)
middle = top + 27 * dip


def low():
    """The parts at the lower edge: Start, apps, pill, and the corner for the note."""
    return [p for p in parts(bar) if p[1] > top - 30]


def at_top():
    """The islands on the strip, from left to right."""
    return [p for p in parts(bar) if p[3] < 100 * dip and p[2] - p[0] > 60 * dip and p[3] - p[1] < 32 * dip]


def large():
    return next((p for p in parts(bar) if p[3] - p[1] > 100 * dip), None)


place = wintypes.RECT()
user32.GetWindowRect(user32.GetForegroundWindow(), ctypes.byref(place))
if place.left <= 24 * dip and place.top <= before[1][1] + 17 * dip and place.right > width / 2:
    check("the strip isn't over the window that was in front", not at_top(), at_top())
corner = [p for p in low() if p[2] == width]
check("only a tiny corner listens for the note", len(corner) == 1 and corner[0][2] - corner[0][0] < 10 * dip, corner)
style = user32.GetWindowLongPtrW(desk, -20)
check("the widgets let clicks through and are not on top", style & 0x80020 == 0x80020 and not style & 8)
check("the widgets are visible", bool(user32.IsWindowVisible(desk)))
above = set()
window = user32.GetWindow(desk, 3)  # GW_HWNDPREV
while window:
    above.add(window)
    window = user32.GetWindow(window, 3)
below, window = set(), user32.GetWindow(desk, 2)  # GW_HWNDNEXT
while window:
    below.add(window)
    window = user32.GetWindow(window, 2)
user32.GetShellWindow.restype = wintypes.HWND
check("the desktop lies below them", user32.GetShellWindow() in below, f"{len(below)} windows")
check("all windows lie above them", user32.GetForegroundWindow() in above, f"{len(above)} windows")
if until(idle, 25):
    front = user32.GetForegroundWindow()
    # With pretended clicks, Windows lets the bar change the focus only until it had it itself.
    test = subprocess.Popen([sys.executable, ROOT / "tools/test_window.py"])
    atexit.register(test.kill)
    window = until(lambda: user32.FindWindowW(None, "Cuttlebar test window"))
    until(lambda: round((low()[1][2] - low()[1][0]) / slot) >= 2)
    time.sleep(0.4)
    click(bar, low()[1][2] - 4 * dip - slot / 2, middle)  # Brings it to the front.
    check("a click on the icon brings the window to the front", until(lambda: user32.GetForegroundWindow() == window, 2))
    until(lambda: len(at_top()) >= 2, 2)
    strip = at_top()
    check("the strip has two islands and the bar one less", len(strip) == 2 and len(low()) == 4, parts(bar))
    name = strip[0]
    click(bar, name[0] + 20 * dip, (name[1] + name[3]) / 2)
    menu = until(large)
    check("the name at the top opens a menu below it", menu is not None and menu[1] >= name[3], menu)
    click(bar, name[0] + 20 * dip, (name[1] + name[3]) / 2)
    check("a second click closes it", until(lambda: large() is None))
    clock = strip[1]
    click(bar, clock[2] - 30 * dip, (clock[1] + clock[3]) / 2)
    opened = until(large)
    check("the clock at the top opens the calendar below it", opened is not None and opened[1] >= clock[3], opened)
    click(bar, clock[2] - 30 * dip, (clock[1] + clock[3]) / 2)
    check("and closes it", until(lambda: large() is None))
    # --only looks at the title, so the icon goes away when the bar hears about the change.
    count = lambda: round((low()[1][2] - low()[1][0]) / slot)
    time.sleep(0.6)  # The list is read after a new window came to the front.
    icons = count()
    # A message, so that the window changes its title itself, like a program does.
    rename = lambda text: user32.SendMessageW(window, 0x0C, 0, ctypes.c_wchar_p(text))  # WM_SETTEXT
    rename("Another title")
    check("a new title of the window in front is noticed", until(lambda: count() < icons, 3), (icons, count()))
    rename("Cuttlebar test window")
    until(lambda: count() == icons, 3)
    place = wintypes.RECT()
    user32.GetWindowRect(window, ctypes.byref(place))

    def round_ones():
        inside = lambda p: p[0] >= place.left and p[2] <= place.right + 2 and place.top <= p[1] <= place.top + 60 * dip
        return next((p for p in parts(bar) if inside(p)), None)

    row = until(round_ones, 2)
    in_front = user32.GetForegroundWindow() == window
    fits = row is not None and abs(place.right - row[2]) < 14 * dip and abs(row[1] - place.top) < 4 * dip
    check("the round buttons are over its own", fits, (row, (place.left, place.top, place.right), "in front" if in_front else "not in front"))
    if row:
        click(bar, (row[0] + row[2]) / 2, (row[1] + row[3]) / 2)
        check("the middle one makes it larger", until(lambda: user32.IsZoomed(window), 2))
        moved = until(lambda: round_ones() is None and any(p[2] == width and p[1] < 60 * dip for p in parts(bar)), 2)
        check("the round buttons follow it", moved, parts(bar))
        time.sleep(0.5)
        # --try reserves no room, so the strip has to make way for the window.
        user32.GetWindowRect(window, ctypes.byref(place))
        islands = [p for p in at_top() if p[2] - p[0] < 260 * dip and p != round_ones() and p[2] < place.right - 20 * dip]
        check("the strip leaves the place to the maximized window", not islands, parts(bar))
        across = [int(place.left + (place.right - place.left) * part) for part in (0.02, 0.1, 0.3, 0.5, 0.7)]
        owners = [user32.WindowFromPoint(wintypes.POINT(x, int(place.top + 24 * dip))) for x in across]
        check("its title belongs to it again", all(o == window for o in owners), [class_of(o) for o in owners])
        check("the clock is on the bar meanwhile, with the way to Quit", len(low()) == 5, low())
        row = until(lambda: next((p for p in at_top() if p[2] > width - 30 * dip), None), 2)
        check("its own buttons are the only thing up there", row is not None and len(at_top()) == 1, at_top())
        click(bar, (row[0] + row[2]) / 2, (row[1] + row[3]) / 2)
        check("the middle one makes it small again", until(lambda: not user32.IsZoomed(window), 2), row)
        check("and the strip comes back", until(lambda: len(at_top()) >= 2, 2), parts(bar))
        time.sleep(0.6)
        user32.GetWindowRect(window, ctypes.byref(place))
        row = until(round_ones, 2) or sys.exit(f"no round buttons: {parts(bar)}, in front: {user32.GetForegroundWindow() == window}")
        click(bar, row[0] + (row[2] - row[0]) / 6, (row[1] + row[3]) / 2)
        check("the left one minimizes it", until(lambda: user32.IsIconic(window), 2))
        if "doesn't animate minimizing" in log():
            print("SKIPPED: minimizing into the icon, because the animation of Windows is switched off now")
        else:
            check("Windows asks for the icon's place", until(lambda: "minimized into their icons" in log(), 2))
        check("the buttons go away with it", until(lambda: round_ones() is None, 2))
    test.kill()
    until(lambda: user32.GetForegroundWindow() == front, 2)
    time.sleep(0.5)
    front = user32.GetForegroundWindow()
    click(bar, corner[0][0] + 3, corner[0][1] + 3)
    opened = until(large)
    check("the corner opens the note", opened is not None and opened[2] > width - 40 * dip, opened)
    until(lambda: user32.GetForegroundWindow() == keys, 2)
    type_into(keys, "A made-up note")
    note = DATA / "note.txt"


    def written():
        try:
            return note.read_text(encoding="utf-8") == "A made-up note"
        except OSError:
            return False  # Not there yet, or being replaced right now.

    saved = until(written, 3)
    check("the note is saved by itself", saved)
    user32.PostMessageW(keys, 0x100, 0x1B, 0)
    check("Escape closes the note", until(lambda: large() is None, 2))
    check("and the focus is back after the note", until(lambda: user32.GetForegroundWindow() == front, 2))
else:
    print("SKIPPED: the note and the round buttons, because somebody uses the PC")
code, text = command("--quit")
check("--quit closes it with everything on", code == 0 and main.wait(5) == 0, text)

finish(before)
