"""What the scripts in this folder share: starting --try, and looking at it from outside."""

import atexit
import ctypes
import re
import shutil
import subprocess
import sys
import time
from ctypes import wintypes
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/cuttlebar.exe"
# Each script has its own folder, so two of them can run at the same time.
DATA = ROOT / "test-data" / "live" / Path(sys.argv[0]).stem
LOG = DATA / "logs/log.txt"


def copy_id(folder):
    """What app.rs puts into the names of a copy with its own data folder."""
    total = 0x811C9DC5
    for byte in str(folder).lower().encode():
        total = (total ^ byte) * 0x01000193 % 2**32
    return f"{total:08x}"


APP = "Cuttlebar"


def window_class(kind):
    """The class of a window of the test copy. The user's own bar has other names."""
    return f"{APP}.{copy_id(DATA)}.{kind}"


user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32")
user32.FindWindowW.restype = wintypes.HWND
user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
user32.GetForegroundWindow.restype = wintypes.HWND
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
user32.GetWindowLongPtrW.argtypes = [wintypes.HWND, ctypes.c_int]
kernel32.OpenProcess.restype = wintypes.HANDLE
kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4

user32.WindowFromPoint.restype = wintypes.HWND
user32.WindowFromPoint.argtypes = [wintypes.POINT]
user32.GetWindowRgn.argtypes = [wintypes.HWND, wintypes.HANDLE]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.GetDpiForWindow.argtypes = [wintypes.HWND]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.IsZoomed.argtypes = user32.IsIconic.argtypes = [wintypes.HWND]
user32.GetWindow.restype = wintypes.HWND
user32.GetWindow.argtypes = [wintypes.HWND, wintypes.UINT]
user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.c_void_p]
gdi32.CreateRectRgn.restype = wintypes.HANDLE
gdi32.GetRegionData.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.c_void_p]
gdi32.DeleteObject.argtypes = [wintypes.HANDLE]

# Without this, Windows would give us scaled coordinates.
user32.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
user32.SetProcessDpiAwarenessContext(-4)  # PER_MONITOR_AWARE_V2

results = []


def check(name, good, detail=""):
    results.append(bool(good))
    print(f"{'pass' if good else 'FAIL'}  {name}{'  (' + str(detail) + ')' if detail != '' else ''}", flush=True)


def until(condition, seconds=6.0):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = condition()
        if value:
            return value
        time.sleep(0.05)
    return condition()


def log():
    return LOG.read_text(encoding="utf-8") if LOG.exists() else ""


def command(*args):
    run = subprocess.run([EXE, *args, "--data-dir", DATA], capture_output=True, text=True, timeout=30)
    return run.returncode, run.stdout.strip()


CLICKABLE = ("--only", "Cuttlebar test window")
# One pin that is never clicked, so the bar isn't empty.
PIN = "[[pin]]\nname = 'Never clicked'\nopen = 'C:\\Windows\\System32\\winver.exe'\n"


# Without the parts at the edges of the screen. They have a run of their own.
PLAIN = "top_strip = false\nquick_note = false\nwidgets = false\n"


def start(*args, config=PLAIN, pins=None):
    """Starts --try with an empty data folder and waits until its bar is up."""
    # The last guard may still have its log open.
    until(lambda: shutil.rmtree(DATA, ignore_errors=True) or not DATA.exists())
    DATA.mkdir(parents=True)
    # Also for a bar that nobody clicks on: its strip would lie on the windows of
    # another part that runs at the same time.
    (DATA / "config.toml").write_text(config, encoding="utf-8")
    if CLICKABLE[0] in args:
        (DATA / "pins.toml").write_text(pins or PIN, encoding="utf-8")
    main = subprocess.Popen([EXE, "--try", *args, "--data-dir", DATA])
    # If this script stops early, nothing of it may stay on the screen.
    atexit.register(lambda: main.poll() is None and main.kill())
    if not until(lambda: "the bar is up" in log()):
        print(log())
        main.kill()
        sys.exit("the bar did not come up")
    return main


def guard_pid():
    found = re.findall(r"guard\[(\d+)\] watching", log())
    return int(found[-1]) if found else None


def class_of(window):
    name = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(wintypes.HWND(window), name, 256)
    return name.value


def alive(pid):
    handle = kernel32.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
    if not handle:
        return False
    running = kernel32.WaitForSingleObject(handle, 0) == 0x102  # WAIT_TIMEOUT
    kernel32.CloseHandle(handle)
    return running


def cpu_seconds(pid):
    handle = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    times = [wintypes.FILETIME() for _ in range(4)]
    kernel32.GetProcessTimes(handle, *times)
    kernel32.CloseHandle(handle)
    return sum((t.dwHighDateTime << 32 | t.dwLowDateTime) / 1e7 for t in times[2:])


class Memory(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
        (name, ctypes.c_size_t) for name in ("peak_set", "set", "a", "b", "c", "d", "pagefile", "peak", "private")]


def private_megabytes(pid):
    handle = kernel32.OpenProcess(0x1000, False, pid)
    memory = Memory(size=ctypes.sizeof(Memory))
    kernel32.K32GetProcessMemoryInfo(wintypes.HANDLE(handle), ctypes.byref(memory), memory.size)
    kernel32.CloseHandle(handle)
    return memory.private / 1e6


def milliseconds_until_up(pid):
    """From the start of the process to the line in the log."""
    handle = kernel32.OpenProcess(0x1000, False, pid)
    times = [wintypes.FILETIME() for _ in range(4)]
    kernel32.GetProcessTimes(handle, *times)
    kernel32.CloseHandle(handle)
    created = (times[0].dwHighDateTime << 32 | times[0].dwLowDateTime) / 1e7 - 11644473600
    line = next(line for line in log().splitlines() if "the bar is up" in line)
    return (datetime.fromisoformat(line[:23]).timestamp() - created) * 1000


def parts(window):
    """The rectangles that take clicks, from left to right."""
    region = gdi32.CreateRectRgn(0, 0, 0, 0)
    user32.GetWindowRgn(window, region)
    size = gdi32.GetRegionData(region, 0, None)
    buffer = (ctypes.c_byte * size)()
    gdi32.GetRegionData(region, size, buffer)
    gdi32.DeleteObject(region)
    count = ctypes.c_uint32.from_buffer(buffer, 8).value
    rects = (wintypes.RECT * count).from_buffer(buffer, 32)
    return sorted((r.left, r.top, r.right, r.bottom) for r in rects)


def click(window, x, y, right=False):
    """Tells our own window about a click, without moving the mouse."""
    place = int(y) << 16 | int(x)
    down, up = (0x204, 0x205) if right else (0x201, 0x202)
    user32.PostMessageW(window, down, 0, place)
    user32.PostMessageW(window, up, 0, place)


def type_into(window, text):
    for letter in text:
        user32.PostMessageW(window, 0x102, ord(letter), 0)  # WM_CHAR


def owner_of_focus():
    owner = wintypes.DWORD()
    user32.GetWindowThreadProcessId(user32.GetForegroundWindow(), ctypes.byref(owner))
    return owner.value


def took_focus(pids, seconds):
    """Looks many times, because the user may move the focus too."""
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if owner_of_focus() in pids:
            return True
        time.sleep(0.03)
    return False


def outside():
    """Everything that --try must leave alone."""
    area = wintypes.RECT()
    user32.SystemParametersInfoW(0x30, 0, ctypes.byref(area), 0)  # SPI_GETWORKAREA
    state = re.search(r"Taskbar now: .*", command("--restore", "--dry-run")[1])
    return state.group(0), (area.left, area.top, area.right, area.bottom)


# Start takes the keyboard for a moment, so a test waits until nobody uses the PC.
# Enter is never sent: it would open an app of the user.
def idle():
    info = (ctypes.c_uint32 * 2)(8, 0)
    user32.GetLastInputInfo(info)
    return (kernel32.GetTickCount() - info[1]) % 2**32 > 3000


def finish(before):
    """The last line of every part."""
    after = outside()
    check("the PC looks the same as before", after == before, after)
    print(f"{sum(results)} of {len(results)} passed")
    sys.exit(not all(results))
