"""Time an interactive zsh to the prompt it takes keys at, on a terminal.

    terminal.py RESULT.json RUNS SEARCH_PATH LABEL=HOME...

hyperfine cannot see this: a zsh with no terminal runs no line editor, so it
draws no right prompt, and an entry marked `defer = true` loads in place. Here
each home's shell is started on a pseudo-terminal, and the clock stops when it
turns bracketed paste on, which the line editor does as it starts to read keys.

The homes take turns, one start each, so a machine's slow spell falls on all of
them; and it is done twice, on the machine as it is and with one busy loop per
CPU, because a start is felt most on a machine that is busy.
"""

import fcntl
import json
import os
import pty
import select
import signal
import statistics
import struct
import subprocess
import sys
import termios
import time

READY = b"\x1b[?2004h"
LIMIT = 30.0  # seconds: past this a start is broken, not slow


def start(home, search):
    env = {"HOME": home, "PATH": search, "TERM": "xterm-256color"}
    captured = os.environ.get("BX_BENCH_CAPTURED")
    if captured:
        env["BX_BENCH_CAPTURED"] = captured
    began = time.perf_counter()
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(home)
        os.execvpe("zsh", ["zsh", "-d", "-i"], env)
    try:
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        seen = b""
        while time.perf_counter() - began < LIMIT:
            if select.select([fd], [], [], 0.1)[0]:
                try:
                    seen += os.read(fd, 65536)
                except OSError:
                    break
                if READY in seen:
                    return (time.perf_counter() - began) * 1000
        sys.exit(f"error: zsh in {home} never took keys; it printed {seen!r}")
    finally:
        # Killed, so no shell saves a history file or outlives its reading.
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        os.close(fd)


def measure(homes, runs, search):
    times = {label: [] for label in homes}
    for home in homes.values():
        start(home, search)  # primed: compinit's dump, the page cache
    for _ in range(runs):
        for label, home in homes.items():
            times[label].append(start(home, search))
    return times


def main():
    result, runs, search = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    homes = dict(arg.split("=", 1) for arg in sys.argv[4:])
    times = {"idle": measure(homes, runs, search)}
    busy = [
        subprocess.Popen(["sh", "-c", "while :; do :; done"])
        for _ in range(os.cpu_count() or 1)
    ]
    try:
        times["pinned"] = measure(homes, runs, search)
    finally:
        for loop in busy:
            loop.kill()
            loop.wait()
    with open(result, "w") as fh:
        json.dump(times, fh, indent=2)
    for load, each in times.items():
        for label, taken in each.items():
            print(
                f"  {load:<7} {label:<9} {statistics.median(taken):7.2f} ms median"
                f"  {min(taken):7.2f} ms best  {max(taken):7.2f} ms worst"
            )


if __name__ == "__main__":
    main()
