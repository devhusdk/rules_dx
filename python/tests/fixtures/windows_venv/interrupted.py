"""Waits for Ctrl-Break, then cleans up with another Python and exits with the code it was given."""

import asyncio
import signal
import subprocess
import sys

CLEANUP = "import sys; sys.stdout.write('cleaned up')"


async def ctrl_break() -> None:
    """Report that the handler is in place and return once Ctrl-Break arrives."""
    loop = asyncio.get_running_loop()
    arrived = asyncio.Event()
    signal.signal(signal.SIGBREAK, lambda *_: loop.call_soon_threadsafe(arrived.set))
    sys.stdout.write("ready\n")
    sys.stdout.flush()
    await arrived.wait()


if __name__ == "__main__":
    asyncio.run(ctrl_break())
    subprocess.run([sys.executable, "-c", CLEANUP], check=True)
    sys.exit(int(sys.argv[1]))
