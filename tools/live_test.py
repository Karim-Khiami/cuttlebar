"""Tests --try and the guard with real processes, in under a minute.

Only uses --try, so the taskbar is never touched. The parts live_bar.py,
live_hide.py, live_pins.py, live_extras.py and live_desk.py need the keyboard focus,
or end a pull of another part by taking it, so they run one after the other. Next to the last one, live_ends.py ends bars in every possible way,
live_update.py lets a copy of the program replace itself, and live_refuse.py
offers it versions that it must not keep. live_move.py turns a bar with the former
name into this one.

Usage: python -X utf8 tools/live_test.py [path to cuttlebar.exe]
"""

import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def begin(part):
    line = [sys.executable, "-X", "utf8", HERE / f"live_{part}.py", *sys.argv[1:]]
    return part, subprocess.Popen(line, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8")


def show(started):
    """What a part printed, and whether everything in it was good."""
    part, process = started
    text, _ = process.communicate()
    print(f"== {part}\n{text}", flush=True)
    return process.returncode == 0


good = [show(begin("bar")), show(begin("hide")), show(begin("pins")), show(begin("extras"))]
good += [show(part) for part in [begin("desk"), begin("ends"), begin("update"), begin("refuse"), begin("move")]]
sys.exit(not all(good))
