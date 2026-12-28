"""One part of live_test.py: the bar, its panels and its settings.

The mouse stays where it is: clicks are messages to our own window.

Rule for these files: a run that gets clicks must start with CLICKABLE. The bar
then knows only the test window. An earlier version clicked on a bar with the
user's apps on it, and closed two of them.
"""

from common import *

before = outside()
# With the user's real apps on it. Nothing gets clicked here, only measured.
main = start()
guard = guard_pid()
speed = milliseconds_until_up(main.pid)
check("it is up within 300 ms", speed < 300, f"{speed:.0f} ms")
took = took_focus((main.pid, guard), 4)  # Icons load, and the graphics device starts.
used = cpu_seconds(main.pid) + cpu_seconds(guard)
took = took_focus((main.pid, guard), 8) or took
used = cpu_seconds(main.pid) + cpu_seconds(guard) - used
check("both use under 1% of a core while idle", used < 0.08, f"{used * 1000:.0f} ms of processor time in 8 s")
size = private_megabytes(main.pid)
check("the bar takes less than 60 MB", size < 60, f"{size:.1f} MB, and {private_megabytes(guard):.1f} MB for the guard")
check("nothing outside changed while it runs", outside() == before)
check("the bar never took the focus", not took)
code, text = command("--quit")
check("--quit closes it", code == 0 and main.wait(5) == 0, text)

# From here on with the test window only.
main = start(*CLICKABLE)
glass, bar = user32.FindWindowW(window_class("Glass"), None), user32.FindWindowW(window_class("Input"), None)
owner = wintypes.DWORD()
user32.GetWindowThreadProcessId(bar, ctypes.byref(owner))
check("the bar's windows belong to the main process", owner.value == main.pid)
if owner.value != main.pid:
    main.kill()
    sys.exit("these windows belong to another copy, so nothing gets clicked")
styles = [user32.GetWindowLongPtrW(w, -20) for w in (glass, bar)]
check("they are on top, never get the focus and are not in Alt+Tab", all(s & 0x08000088 == 0x08000088 for s in styles))
check("the glass lets clicks through", styles[0] & 0x80020 == 0x80020)
check("both are visible", all(user32.IsWindowVisible(w) for w in (glass, bar)))
time.sleep(1)
islands = parts(bar)
check("four islands take clicks", len(islands) == 4, islands)
dip = user32.GetDpiForWindow(bar) / 96
slot = 48 * dip
dot, (left, top, right, bottom), pill, clock = islands
middle = (top + bottom) // 2
hit = user32.WindowFromPoint(wintypes.POINT(left + 20, middle))
check("a click on an island reaches the bar", hit == bar)
between = user32.WindowFromPoint(wintypes.POINT((right + pill[0]) // 2, middle))
above = user32.WindowFromPoint(wintypes.POINT(left + 20, top - 20))
check("a click beside or above it doesn't", between not in (bar, glass) and above not in (bar, glass))
if right - left > 1.6 * slot:
    main.kill()
    sys.exit("there is more on the bar than the one pin, so nothing gets clicked")

def low():
    """The islands without a panel: Start, apps, pill, clock."""
    return [p for p in parts(bar) if p[1] > top - 30]


# The pill. Nothing here touches the music or the volume of this PC.
def panel():
    return next((p for p in parts(bar) if p[1] < top - 60), None)


def press_pill():
    click(bar, low()[2][0] + 20 * dip, middle)


press_pill()
opened = until(panel)
check("a click on the pill opens its panel", opened is not None and opened[3] < top, opened)
if opened:
    click(bar, opened[0] + 90 * dip, opened[1] + 236 * dip)  # Five minutes.
    time.sleep(0.4)
    check("the panel stays open while it is used", panel() == opened, panel())
    click(bar, opened[0] + 300 * dip, opened[1] + 236 * dip)  # Stops the timer.
press_pill()
check("a second click closes it", until(lambda: panel() is None))


# Quick settings. Only pages are opened: no switch and no slider is touched.
def press_status():
    click(bar, low()[3][0] + 24 * dip, middle)


press_status()
opened = until(panel)
check("a click on the signs opens quick settings", opened is not None and opened[3] < top, opened)
if opened:
    time.sleep(1.5)  # Brightness, radios and background programs arrive.
    first = panel()
    check("they fill up", first[3] - first[1] > 240 * dip, first)
    # The circle of the theme's tile. It only changes the test copy's own look.
    click(bar, first[0] + 219 * dip, first[1] + 175 * dip)
    config = DATA / "config.toml"
    check("a click puts on the next theme", until(lambda: 'theme = "dark"' in config.read_text(encoding="utf-8")))
    check("quick settings stay open for that", panel() == first, panel())
    click(bar, first[2] - 60 * dip, first[1] + 43 * dip)  # The right part of the Bluetooth tile.
    check("a tile opens its page", until(lambda: panel() != first), panel())
    page = panel()
    click(bar, page[0] + 27 * dip, page[1] + 27 * dip)  # Back.
    check("and the arrow leads back", until(lambda: panel() == first), panel())
press_status()
check("a second click closes quick settings", until(lambda: panel() is None))

# The calendar with the notifications. None of them is touched or printed.
click(bar, low()[3][2] - 30 * dip, middle)
opened = until(panel)
check("a click on the clock opens the calendar", opened is not None and opened[3] < top, opened)
if opened:
    click(bar, opened[2] - 34 * dip, opened[1] + 31 * dip)  # The next month.
    time.sleep(0.4)
    check("it stays open while it is used", panel() is not None)
click(bar, low()[3][2] - 30 * dip, middle)
check("a second click closes the calendar", until(lambda: panel() is None))


# Start takes the keyboard for a moment, so this waits until nobody uses the PC.
# Enter is never sent: it would open an app of the user.


def press_dot():
    click(bar, low()[0][0] + 20 * dip, middle)


if until(idle, 25):
    keys = user32.FindWindowW(window_class("Keys"), None)
    front = user32.GetForegroundWindow()
    press_dot()
    opened = until(panel)
    check("a click on the dot opens Start", opened is not None, opened)
    check("Start has the keyboard", until(lambda: user32.GetForegroundWindow() == keys, 2))
    type_into(keys, "6*7")
    time.sleep(0.6)
    user32.PostMessageW(keys, 0x100, 0x1B, 0)  # Escape clears the text.
    time.sleep(0.3)
    check("Escape first only clears the text", panel() is not None)
    user32.PostMessageW(keys, 0x100, 0x1B, 0)
    check("then it closes Start", until(lambda: panel() is None))
    check("the focus is back where it was", until(lambda: user32.GetForegroundWindow() == front, 2))
    press_dot()
    until(panel)
    press_dot()
    check("a second click on the dot closes it too", until(lambda: panel() is None))
    check("and gives the focus back", until(lambda: user32.GetForegroundWindow() == front, 2))
    press_dot()
    opened = until(panel)
    time.sleep(1.5)  # The apps arrive.
    click(bar, opened[0] + 73 * dip, opened[1] + 142 * dip, right=True)  # The first app. Its menu only opens and closes.
    time.sleep(0.4)
    user32.PostMessageW(keys, 0x100, 0x1B, 0)
    time.sleep(0.4)
    check("a right click in Start opens a menu, and Escape closes only that", panel() == opened, panel())
    user32.PostMessageW(keys, 0x100, 0x1B, 0)
    check("the next Escape closes Start", until(lambda: panel() is None))
    until(lambda: user32.GetForegroundWindow() == front, 2)
    print("how it got the focus:", "with the hotkey" if "trying the hotkey" in log() else "directly")
else:
    print("SKIPPED: Start with the keyboard, because somebody uses the PC")
front = user32.GetForegroundWindow()

# A window of our own appears, gets a menu, is pinned and closed.
test = subprocess.Popen([sys.executable, ROOT / "tools/test_window.py"])
atexit.register(test.kill)
wider = until(lambda: round((low()[1][2] - low()[1][0] - right + left) / slot) == 1)
check("a new window gets an icon", wider, low()[1])


def menu_of_the_last_app():
    right = low()[1][2]
    click(bar, right - 4 * dip - slot / 2, middle, right=True)
    until(lambda: len(parts(bar)) > 4)
    return next((p for p in parts(bar) if p[1] < top - 60), None)


def choose(menu, from_below):
    """The rows are 34 high, and the menu ends 6 below the last one."""
    click(bar, (menu[0] + menu[2]) / 2, menu[3] - (6 + 34 * from_below + 17) * dip)


# Previews need the real pointer, because Windows reports that a pretended one
# isn't there. It goes back to its place right after.
if until(idle, 25):
    old = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(old))
    x = int(low()[1][2] - 4 * dip - slot / 2)
    user32.SetCursorPos(x, middle)
    time.sleep(0.05)
    user32.SetCursorPos(x - 1, middle)
    opened = until(panel, 2)
    check("a resting pointer opens a preview", opened is not None, opened)
    if opened:
        user32.SetCursorPos((opened[0] + opened[2]) // 2, (opened[1] + opened[3]) // 2)
        time.sleep(0.6)
        check("it stays open under the pointer", panel() == opened)
    user32.SetCursorPos(6, middle // 2)  # Where the user had it can be on the panel.
    check("it closes when the pointer leaves", until(lambda: panel() is None, 2))
    user32.SetCursorPos(old.x, old.y)
    front = user32.GetForegroundWindow()
    click(bar, low()[3][2] - 20 * dip, middle, right=True)
    menu = until(panel)
    click(bar, (menu[0] + menu[2]) / 2, menu[1] + (6 + 34 + 17) * dip)
    opened = until(lambda: next((p for p in parts(bar) if p[3] < top - 100), None), 2)
    check("'Show all windows' opens the list", opened is not None, opened)
    keys = user32.FindWindowW(window_class("Keys"), None)
    check("the list has the keyboard", until(lambda: user32.GetForegroundWindow() == keys, 2))
    user32.PostMessageW(keys, 0x100, 0x1B, 0)
    check("Escape closes it", until(lambda: panel() is None, 2))
    check("and the focus is back", until(lambda: user32.GetForegroundWindow() == front, 2))
else:
    print("SKIPPED: previews and the list, because somebody uses the PC")

# The settings window. It changes only the file of this test.
config = DATA / "config.toml"


def says(line):
    return until(lambda: line in config.read_text(encoding="utf-8"), 2)


def open_settings():
    click(bar, low()[3][2] - 20 * dip, middle, right=True)
    menu = until(panel)
    click(bar, (menu[0] + menu[2]) / 2, menu[1] + (6 + 27 + 34 + 17) * dip)
    return until(lambda: next((p for p in parts(bar) if p[3] - p[1] > 500 * dip), None), 2)


if until(idle, 25):
    front = user32.GetForegroundWindow()
    opened = open_settings()
    check("'Settings' in the bar's menu opens the window", opened is not None, opened)
    height = low()[0][3] - low()[0][1]

    def press(x, y):
        click(bar, opened[0] + x * dip, opened[1] + y * dip)

    def row(number):
        """The middle of a row, counted from 0."""
        return 62 + 66 * number + 33

    press(640, row(1) - 8)
    check("a click on a round sample puts on that theme", says('theme = "midnight"'))
    # The drawings of the styles: 46 from one to the next.
    style = lambda number: press(416 + 46 * number, row(0) - 14)
    for number, name, count in ((3, "harbor", 1), (4, "shore", 1), (5, "buoys", 5), (6, "drift", 4), (1, "pebble", 4)):
        style(number)
        good = says(f'style = "{name}"') and until(lambda: len(low()) == count, 2)
        check(f"a click puts on the style {name}", good, low())
    press(742, row(6))
    check("a larger bar is saved", says("size = 105"))
    grown = until(lambda: low()[0][3] - low()[0][1] > height, 2)
    check("and the bar is larger at once", grown, (height, low()[0]))
    press(646, row(6))
    check("and back again", says("size = 100") and until(lambda: low()[0][3] - low()[0][1] == height, 2))
    press(60, 62 + 40 + 18)  # The page of the bar.
    before_it, wide = low()[0][0], user32.GetSystemMetrics(0)
    press(675, row(0))
    check("the bar goes to the left", says('bar_place = "left"') and until(lambda: low()[0][0] < 40 * dip, 2), low()[0])
    press(731, row(0))
    check("and to the right", says('bar_place = "right"') and until(lambda: low()[-1][2] > wide - 40 * dip, 2), low()[-1])
    press(612, row(0))
    check("and back to the middle", says('bar_place = "center"') and until(lambda: low()[0][0] == before_it, 2), low()[0])
    press(736, row(3))
    check("a switch is saved at once", says("previews = false"))
    press(749, 31)
    check("the cross closes the window", until(lambda: panel() is None, 2))
    check("and the focus is back after that", until(lambda: user32.GetForegroundWindow() == front, 2))

    # A change by hand counts as soon as the settings window opens.
    text = config.read_text(encoding="utf-8")
    config.write_text(text.replace('auto_hide = "never"', 'auto_hide = "always"'), encoding="utf-8")
    opened = open_settings()
    press(749, 31)
    thin = until(lambda: len(parts(bar)) == 1 and parts(bar)[0][3] - parts(bar)[0][1] <= 3 * dip, 3)
    check("a bar that hides leaves only a line at the edge", thin, parts(bar))
    line = parts(bar)[0]
    user32.PostMessageW(bar, 0x200, 0, line[1] << 16 | 900)  # WM_MOUSEMOVE
    check("and comes back when the pointer touches it", until(lambda: len(parts(bar)) == 4, 1), parts(bar))
    config.write_text(text, encoding="utf-8")
    until(lambda: len(parts(bar)) == 1, 3)
    user32.PostMessageW(bar, 0x200, 0, line[1] << 16 | 900)
    until(lambda: len(parts(bar)) == 4, 1)
    opened = open_settings()
    press(749, 31)
    until(lambda: panel() is None, 2)
    time.sleep(1.2)
    check("without the setting it stays", len(parts(bar)) == 4, parts(bar))
else:
    print("SKIPPED: the settings window, because somebody uses the PC")
front = user32.GetForegroundWindow()

menu = menu_of_the_last_app()
check("a right click opens a menu above the bar", menu is not None and menu[3] < top, menu)
choose(menu, 2)
pins = DATA / "pins.toml"
check("'Keep on the bar' saves the pin", until(lambda: pins.exists() and "python" in pins.read_text(encoding="utf-8").lower()))
check("and closes the menu", until(lambda: len(parts(bar)) == 4))
choose(menu_of_the_last_app(), 1)
check("'Close' closes the window", until(lambda: test.poll() is not None))
time.sleep(0.3)
check("the pin stays on the bar", round((low()[1][2] - low()[1][0] - right + left) / slot) == 1)
choose(menu_of_the_last_app(), 1)  # The last row puts it into a folder.
check("'Remove from the bar' takes it off", until(lambda: "python" not in pins.read_text(encoding="utf-8").lower()))

# The same window again, and this time its process is ended.
test = subprocess.Popen([sys.executable, ROOT / "tools/test_window.py"])
atexit.register(test.kill)
until(lambda: round((low()[1][2] - low()[1][0] - right + left) / slot) == 1)
time.sleep(0.4)
menu = menu_of_the_last_app()
choose(menu, 0)
time.sleep(0.5)
check("'End app' asks first", test.poll() is None and until(panel) is not None)
choose(panel(), 0)
check("the second click ends it", until(lambda: test.poll() is not None) and test.returncode == 1)
check("the focus never moved", user32.GetForegroundWindow() == front)

code, text = command("--try")
check("a second copy is refused", code == 1 and "already running" in text, text)
guard = guard_pid()
right = max(p[2] for p in parts(bar))
click(bar, right - 20 * dip, middle, right=True)
until(lambda: len(parts(bar)) > 4)
choose(next(p for p in parts(bar) if p[1] < top - 60), 0)
check("'Quit' in the bar's own menu closes it", until(lambda: main.poll() is not None) and main.returncode == 0)
check("the guard has nothing to do and ends", until(lambda: not alive(guard)) and "Nothing" in log())
check("no state is left behind", not (DATA / "practice.toml").exists() and not (DATA / "guard.toml").exists())

finish(before)
