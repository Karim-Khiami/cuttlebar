"""One part of live_test.py: a folder on the bar, unread messages, the volume of one
app, and files that are dropped on an icon.

Everything belongs to this test: the pins start pythonw.exe with a small script, and
the messages, the sound and the file are its own too. The sound is silent.
"""

import json
import struct
import wave

from common import *

SAID = DATA / "said.txt"
WRITE = DATA / "write.py"
CHAT = DATA / "chat.py"
FILE = DATA / "a letter, with commas.txt"
PYTHONW = Path(sys.executable).with_name("pythonw.exe")
SILENCE = DATA / "silence.wav"


def pin(name, table="pin", exe=None):
    # With a program, its windows belong to the pin. Without one, no window does.
    known = f"exe = '{exe}'" if exe else f'app_id = "Cuttlebar.Test.{name}"'
    return f"""[[{table}]]
name = "{name}"
open = '{PYTHONW}'
args = '"{WRITE}" "{SAID}" {name}'
{known}
"""


FOLDER = '[[pin]]\nname = "Tools"\nopen = ""\n' + pin("Inner", "pin.inside") + pin("Other", "pin.inside")


def order():
    return re.findall(r'^name = "(.*)"', (DATA / "pins.toml").read_text(encoding="utf-8"), re.M)


def said():
    return SAID.read_text(encoding="utf-8").splitlines() if SAID.exists() else []


def picture(rect):
    """The colors on a part of the screen."""
    left, top, right, bottom = map(int, rect)
    width, height = right - left, bottom - top
    screen = user32.GetDC(None)
    memory = gdi32.CreateCompatibleDC(screen)
    bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
    gdi32.SelectObject(memory, bitmap)
    gdi32.BitBlt(memory, 0, 0, width, height, screen, left, top, 0x00CC0020)
    header = struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(memory, bitmap, 0, height, pixels, header, 0)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(memory)
    user32.ReleaseDC(None, screen)
    return pixels.raw


user32.GetDC.restype = gdi32.CreateCompatibleDC.restype = gdi32.CreateCompatibleBitmap.restype = wintypes.HANDLE
user32.GetDC.argtypes = [wintypes.HWND]
user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HANDLE]
gdi32.CreateCompatibleDC.argtypes = gdi32.DeleteDC.argtypes = [wintypes.HANDLE]
gdi32.CreateCompatibleBitmap.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_int]
gdi32.SelectObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
gdi32.BitBlt.argtypes = [wintypes.HANDLE] + [ctypes.c_int] * 4 + [wintypes.HANDLE, ctypes.c_int, ctypes.c_int, wintypes.DWORD]
gdi32.GetDIBits.argtypes = [wintypes.HANDLE, wintypes.HANDLE, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_char_p, wintypes.UINT]


def changes(rect, before, share=0.01):
    """At least this part of the pixels is clearly different."""
    now = picture(rect)
    different = sum(max(abs(a - b) for a, b in zip(now[i:i + 3], before[i:i + 3])) > 40 for i in range(0, len(now), 4))
    return different > len(now) / 4 * share


def carry(start, end):
    """Moves the real mouse, as a hand would."""
    for step in range(1, 16):
        user32.SetCursorPos(*(a + (b - a) * step // 15 for a, b in zip(start, end)))
        user32.mouse_event(1, 0, 0, 0, 0)
        time.sleep(0.03)


def wheel(x, turns):
    place = wintypes.POINT(int(x), int(middle))
    user32.ClientToScreen(bar, ctypes.byref(place))
    user32.PostMessageW(bar, 0x20A, (int(turns * 120) & 0xFFFF) << 16, place.y << 16 | place.x & 0xFFFF)


user32.ClientToScreen.argtypes = [wintypes.HWND, ctypes.c_void_p]

# A window that plays silence and writes its own volume into its title, so nothing
# else has to be asked. It is off the screen and never takes the focus.
CHAT_TEXT = r'''
import ctypes, sys, winsound
from ctypes import wintypes
user32 = ctypes.WinDLL("user32"); winmm = ctypes.WinDLL("winmm")
winsound.PlaySound(sys.argv[1], winsound.SND_FILENAME | winsound.SND_ASYNC | winsound.SND_LOOP)
user32.CreateWindowExW.restype = wintypes.HWND
user32.CreateWindowExW.argtypes = [wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD] + [ctypes.c_int] * 4 + [ctypes.c_void_p] * 4
window = user32.CreateWindowExW(0x40000, "Static", "Cuttlebar test window", 0xCF0000, 90, 90, 420, 260, None, None, None, None)
user32.ShowWindow(wintypes.HWND(window), 4)
level = wintypes.DWORD()
message = wintypes.MSG()
user32.SetTimer(wintypes.HWND(window), 1, 60, None)
last = None
while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
    if message.message == 0x113:
        winmm.waveOutGetVolume(ctypes.c_void_p(0), ctypes.byref(level))
        now = round((level.value & 0xFFFF) / 655.35)
        if now != last:
            last = now
            open(sys.argv[2], "w").write(str(now))
    user32.DispatchMessageW(ctypes.byref(message))
'''

before = outside()
main = start(*CLICKABLE, pins=FOLDER + pin("Chat", exe=sys.executable) + pin("Opener", exe=PYTHONW))
WRITE.write_text("import sys\nopen(sys.argv[1], 'a', encoding='utf-8').write(' '.join(sys.argv[2:]) + '\\n')\n", encoding="utf-8")
CHAT.write_text(CHAT_TEXT, encoding="utf-8")
FILE.write_text(f"open(r'{SAID}', 'a', encoding='utf-8').write('dropped\\n')\n", encoding="utf-8")
with wave.open(str(SILENCE), "wb") as sound:
    sound.setparams((1, 2, 8000, 0, "NONE", ""))
    sound.writeframes(bytes(16000))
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
check("the folder and two pins are on the bar", round((right - left) / slot) == 3, order())
if round((right - left) / slot) != 3:
    main.kill()
    sys.exit("something else is on the bar, so nothing gets clicked")
edge = (right - left - 3 * slot) / 2
icons = [left + edge + slot * (n + 0.5) for n in range(3)]
front = user32.GetForegroundWindow()
at_rest = len(parts(bar))

click(bar, icons[0], middle)
check("a click on the folder opens its panel", until(lambda: len(parts(bar)) > at_rest, 3), len(parts(bar)))
panel = min(parts(bar), key=lambda r: r[1])
check("it is right above the folder", panel[0] < icons[0] < panel[2] and panel[3] < top, panel)
check("the focus stays where it is", user32.GetForegroundWindow() == front)
# The name is above the apps, and each of them has 88 dips.
click(bar, panel[0] + (12 + 44) * dip, panel[1] + (44 + 40) * dip)
check("a click there starts the app", until(lambda: said() == ["Inner"], 8), said())
check("and the panel goes away", until(lambda: len(parts(bar)) == at_rest, 3))
check("the folder is in the file", order() == ["Tools", "Inner", "Other", "Chat", "Opener"], order())

corner = wintypes.POINT(int(icons[1]), int(top))
user32.ClientToScreen(bar, ctypes.byref(corner))
corner = (corner.x, corner.y, corner.x + slot / 2, corner.y + slot / 2)
level = DATA / "level.txt"
chat = subprocess.Popen([sys.executable, CHAT, SILENCE, level], creationflags=0x08000000)
atexit.register(chat.kill)
window = until(lambda: user32.FindWindowW("Static", "Cuttlebar test window"), 8)
read = lambda: level.read_text() if level.exists() else ""
check("the test app plays", until(read, 8) != "", read())
time.sleep(1.2)
plain = picture(corner)
rename = lambda title: user32.SendMessageW(window, 0xC, 0, ctypes.c_wchar_p(title))  # WM_SETTEXT
rename("(3) Cuttlebar test window")
check("three messages in the title are on the icon", until(lambda: changes(corner, plain, 0.1), 4))
rename("Cuttlebar test window")
check("and go away with them", until(lambda: not changes(corner, plain, 0.05), 4))
first = int(read() or 0)
user32.PostMessageW(bar, 0x200, 0, int(middle) << 16 | int(icons[1]))
wheel(icons[1], -4)
check("the wheel makes only this app quieter", until(lambda: read() == str(first - 20), 5), f"{first} -> {read()}")
wheel(icons[1], 2)
check("and louder again", until(lambda: read() == str(first - 10), 5), read())
wheel(icons[1], 4)
until(lambda: read() == str(first), 5)
check("the focus never moved", user32.GetForegroundWindow() == front)

if until(idle, 25):
    # The real way of a file: a window of another program, the mouse, and OLE.
    source = subprocess.Popen(["powershell", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", ROOT / "tools/drag_source.ps1", FILE], stdout=subprocess.PIPE, text=True, creationflags=0x08000000)
    atexit.register(source.kill)
    place = json.loads(source.stdout.readline() or "null")
    target = wintypes.POINT(int(icons[2]), int(middle))
    user32.ClientToScreen(bar, ctypes.byref(target))
    over_chat = (target.x - int(slot), target.y)
    user32.ShowWindow(window, 7)  # SW_SHOWMINNOACTIVE
    old = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(old))
    user32.SetCursorPos(place["x"], place["y"])
    time.sleep(0.2)
    if user32.WindowFromPoint(wintypes.POINT(place["x"], place["y"])) == place["window"]:
        user32.mouse_event(2, 0, 0, 0, 0)
        carry((place["x"], place["y"]), over_chat)
        check("resting on an icon brings its window back", until(lambda: not user32.IsIconic(window), 3))
        carry(over_chat, (target.x, target.y))
        time.sleep(0.4)
        user32.mouse_event(4, 0, 0, 0, 0)
        effect = until(lambda: source.stdout.readline().strip(), 5)
        check("the bar takes the file", effect in ("Copy", "Link"), effect)
        # The file is a small script that says so.
        check("and starts the app with it", until(lambda: said()[1:] == ["dropped"], 8), said())
    else:
        print("SKIPPED: dropping a file, because another window is above the test's own")
    user32.SetCursorPos(old.x, old.y)
    source.kill()
else:
    print("SKIPPED: dropping a file, because somebody uses the PC")

chat.kill()
check("nothing went wrong on the way", "didn't start" not in log() and "sound:" not in log() and "dragging files" not in log())
code, text = command("--quit")
check("--quit closes it", code == 0 and main.wait(5) == 0, text)

finish(before)
