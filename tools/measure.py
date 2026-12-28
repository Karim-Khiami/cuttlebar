"""The three targets, measured for longer than in live_test.py. Takes about 12 minutes.

Starts --try with the default settings and only looks at it. The bar shows the
real apps meanwhile, but nothing is clicked.

Usage: python tools/measure.py [path to cuttlebar.exe]
"""

import statistics

from common import *

starts = []
for _ in range(10):
    main = start()
    starts.append(milliseconds_until_up(main.pid))
    command("--quit")
    main.wait(8)
print("up after:", ", ".join(f"{s:.0f}" for s in starts), "ms")
check("half of the starts take under 300 ms", statistics.median(starts) < 300, f"median {statistics.median(starts):.0f}, worst {max(starts):.0f} ms")

main = start()
guard = guard_pid()
time.sleep(5)
begin, used = time.monotonic(), cpu_seconds(main.pid) + cpu_seconds(guard)
time.sleep(300)
sizes = private_megabytes(main.pid), private_megabytes(guard)
check("under 60 MB after 5 minutes", sizes[0] < 60, f"{sizes[0]:.1f} MB, and {sizes[1]:.1f} MB for the guard")
time.sleep(300)
used = cpu_seconds(main.pid) + cpu_seconds(guard) - used
share = used / (time.monotonic() - begin) * 100
check("under 1% of a core over 10 minutes", share < 1, f"{share:.2f}%, {used:.1f} s")
command("--quit")
check("it closes", main.wait(8) == 0)
sys.exit(not all(results))
