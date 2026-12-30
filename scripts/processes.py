"""What verify-keelrsd.py and verify-crew.py share: waiting, and the processes of a folder."""

import contextlib
import os
import signal
import subprocess
import time

# What agent-workspace gives each agent. A crew's agent may run a verify script,
# so its own must not reach what the script starts.
CREW = ("BEADS_ACTOR", "BEADS_DIR", "AGENT_WORKSPACE_AGENT", "AGENT_WORKSPACE_PROJECT")


def until(ready, seconds, every=0.05):
    """What `ready()` gives once it is true, or its last value after `seconds`."""
    end = time.monotonic() + seconds
    while not (done := ready()) and time.monotonic() < end:
        time.sleep(every)
    return done


def running(folder):
    """The processes that work in `folder` or below it: pid and command.

    Another job can run the same command, so a command line does not say whose it is.
    """
    # `+D` is the folder and all below it. Its exit code does not say whether it found any.
    lsof = ["lsof", "-atw", "-u", str(os.getuid()), "-d", "cwd", "+D", folder]
    pids = subprocess.run(lsof, capture_output=True, text=True).stdout.split()
    if not pids:
        return []
    shown = subprocess.run(["ps", "-o", "pid=,command=", "-p", ",".join(pids)], capture_output=True, text=True).stdout
    return [line.strip() for line in shown.splitlines()]


def kill_left(folder):
    """Kills the processes that still work in `folder`."""
    for line in running(folder):
        with contextlib.suppress(ProcessLookupError):  # it ended by itself
            os.kill(int(line.split()[0]), signal.SIGKILL)
