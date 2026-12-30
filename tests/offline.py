"""Runs a command with no network except this computer itself.

Usage (as root): unshare --net python3 tests/offline.py <command> [arguments]

A new network namespace starts with even its loopback device turned off, so
this turns that on, checks nothing else is reachable, then runs the command.
"""

import fcntl
import os
import socket
import struct
import sys

SIOCSIFFLAGS = 0x8914
IFF_UP = 1

with socket.socket() as control:
    fcntl.ioctl(control, SIOCSIFFLAGS, struct.pack("16sh", b"lo", IFF_UP))

interfaces = [name for _, name in socket.if_nameindex() if not name.startswith(("lo", "tunl", "sit", "gre", "ip", "erspan"))]
if interfaces:
    sys.exit(f"Networking isn't blocked: found {interfaces}. Run this through `unshare --net`.")

os.execvp(sys.argv[1], sys.argv[1:])
