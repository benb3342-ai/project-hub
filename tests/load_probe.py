"""Checks that a full team can work at once without noticeable delay.

Usage: python3 tests/load.py <path to project-hub>

Fills a project with 2,000 work items, signs 30 people in, then has them all
load the board and move cards for 15 seconds. That is far busier than real use,
where each browser checks for changes every 15 seconds.
"""

import json
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

LOG = []
DISK = []
PEOPLE = 30
ITEMS = 2000
SECONDS = 15
ADDRESS = "http://127.0.0.1:18081/api"
PASSWORD = "correct horse battery"


def call(method, path, body=None, cookie=""):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(ADDRESS + path, data, {"Content-Type": "application/json", "Cookie": cookie}, method=method)
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response), (response.headers.get("Set-Cookie") or "").split(";")[0]


def work(email, project, timings, failures, everyone_ready):
    try:
        _, cookie = call("POST", "/login", {"email": email, "password": PASSWORD})
        states = [state["id"] for state in project["states"]]
        # Checking passwords is slow on purpose, so let everyone finish signing in before timing anything.
        everyone_ready.wait(timeout=60)
        stop_at = time.time() + SECONDS
        while time.time() < stop_at:
            started = time.perf_counter()
            items, _ = call("GET", f"/projects/{project['id']}/items", cookie=cookie)
            timings["Load the board"].append(time.perf_counter() - started); LOG.append((time.perf_counter(), time.perf_counter() - started, "Load the board"))
            card, target = random.sample(items, 2)
            started = time.perf_counter()
            move = {"before_id": target["id"], "changes": {"state_id": random.choice(states)}}
            call("POST", f"/items/{card['id']}/move", move, cookie)
            timings["Move a card"].append(time.perf_counter() - started); LOG.append((time.perf_counter(), time.perf_counter() - started, "Move a card"))
            time.sleep(random.uniform(0.5, 1.5))
    except Exception as problem:
        failures.append(problem)


def probe(folder, stop):
    """Times how long the disk takes to confirm a small write, in the same folder as the data."""
    import os
    with open(folder + "/probe", "wb") as file:
        while not stop.is_set():
            started = time.perf_counter()
            file.write(b"x" * 4096); file.flush(); os.fdatasync(file.fileno())
            DISK.append((time.perf_counter(), time.perf_counter() - started))
            time.sleep(0.05)


def main():
    folder = tempfile.mkdtemp(prefix="project-hub-load-")
    server = subprocess.Popen([sys.argv[1], "serve", "--data", folder, "--listen", "127.0.0.1:18081"], stdout=subprocess.PIPE)
    try:
        server.stdout.readline()
        _, admin = call("POST", "/setup", {"name": "Person 0", "email": "0@example.com", "password": PASSWORD})
        call("POST", "/projects", {"name": "Load", "key": "LOAD"}, admin)
        project, _ = call("GET", "/projects/LOAD", cookie=admin)
        for number in range(1, PEOPLE):
            person, _ = call("POST", "/users", {"name": f"Person {number}", "email": f"{number}@example.com", "password": PASSWORD}, admin)
            call("PUT", f"/projects/{project['id']}/members/{person['id']}", {"role": "member"}, admin)
        for number in range(ITEMS):
            call("POST", f"/projects/{project['id']}/items", {"title": f"Work item {number}", "points": 1}, admin)

        timings = {"Load the board": [], "Move a card": []}
        failures = []
        everyone_ready = threading.Barrier(PEOPLE)
        people = [
            threading.Thread(target=work, args=(f"{number}@example.com", project, timings, failures, everyone_ready))
            for number in range(PEOPLE)
        ]
        stop = threading.Event(); prober = threading.Thread(target=probe, args=(folder, stop)); prober.start()
        for person in people:
            person.start()
        for person in people:
            person.join()

        stop.set(); prober.join()
        zero = min(t for t, _ in DISK)
        print("slowest requests (at, took):", [(round(t - zero, 1), round(d, 2)) for t, d, _ in sorted(LOG, key=lambda e: -e[1])[:12]])
        print("slowest disk writes (at, took):", [(round(t - zero, 1), round(d, 2)) for t, d in sorted(DISK, key=lambda e: -e[1])[:6]])
        slow = False
        for action, seconds in timings.items():
            seconds.sort()
            typical, slowest = seconds[len(seconds) // 2], seconds[int(len(seconds) * 0.95)]
            slow |= slowest > 0.5
            print(f"{action}: {len(seconds)} times, typically {typical * 1000:.0f} ms, 95% within {slowest * 1000:.0f} ms")
        if failures or slow:
            sys.exit(f"Failed: {failures or 'too slow'}")
    finally:
        server.terminate()
        server.wait()
        shutil.rmtree(folder)


main()
