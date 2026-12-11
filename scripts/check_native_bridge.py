#!/usr/bin/env python3
"""Exercise the native bridge only against an owned synthetic Wine fixture.

Run under a private Xvfb. This creates a fresh Wine prefix and never selects a
game process, broadcasts keys, or changes the user's game prefix.
"""
import json
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/x86_64-pc-windows-gnu/debug"


def line(process, timeout=10):
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ)
    try:
        if not selector.select(timeout):
            raise AssertionError("Fixture/helper response timed out")
        raw = process.stdout.readline()
        assert raw and len(raw) <= 16385, "Missing/oversized response"
        return json.loads(raw)
    finally:
        selector.close()


def request(host, sequence, command, **fields):
    payload = dict(version=1, sequence=sequence, command=dict(op=command, **fields))
    host.stdin.write((json.dumps(payload) + "\n").encode())
    host.stdin.flush()
    return line(host)


def cast(slot, tick):
    rule = dict(id=1, name="Synthetic", enabled=True, priority=0,
                predicate="TargetHostile", action=dict(kind={"Ability": slot},
                primitive="Tap", keys=[str(slot)], duration_ms=0,
                contract_revision=1, targeted=True), trigger="OncePerEntry",
                enter_range=2400.0, exit_range=2450.0, hard_range=2400.0,
                uncertainty=25.0, dwell_ms=0, minimum_interval_ms=50)
    return dict(slot="two" if slot == 2 else "three", rule_id=1,
                deadline_tick=tick, config=dict(enabled=True, rules=[rule]),
                context=dict(session=1, generation=0, world=65536, pawn=131072,
                owner=1, target=196608, target_id=2, target_index=1))


def run_case(env, wine, nested=False, enable=True, expire=False):
    fixture = host = None
    with tempfile.TemporaryFile(mode="w+") as errors:
        try:
            args = [wine, str(BIN / "dcuo-native-fixture.exe"), "--lifetime-ms", "8000"]
            if nested:
                args.append("--nested-only")
            fixture = subprocess.Popen(args, env=env, stdout=subprocess.PIPE,
                                       stderr=errors, bufsize=0)
            target = line(fixture, 20)
            assert target["fixture"] and target["pid"] and target["tid"] and target["xid"]
            dll = "Z:" + str(BIN / "dcuo_native_bridge.dll").replace("/", "\\")
            args = [wine, str(BIN / "dcuo-native-host.exe"), "--dll", dll,
                    "--xid" if not nested else "--pid", str(target["xid"] if not nested else target["pid"]), "--fixture"]
            if enable:
                args.append("--enable-casts")
            host = subprocess.Popen(args, env=env, stdin=subprocess.PIPE,
                                    stdout=subprocess.PIPE, stderr=errors,
                                    bufsize=0)
            hello = line(host)
            assert hello["sequence"] == 0 and hello["identity"]["process_id"] == target["pid"]
            observed = request(host, 1, "observe")
            assert observed["outcome"] == "observed", observed
            assert observed["proof"]["callback_thread"] == target["tid"]
            assert observed["proof"]["fixture"]
            assert "down=0 up=0" in observed["reason"], observed
            if expire:
                assert nested and enable and not observed["proof"]["top_level"], observed
                # Submit a still-valid request with some of its original budget
                # already consumed. Repeated unsafe callbacks must preserve this
                # absolute deadline rather than restarting it on each deferral.
                deadline = observed["tick"] + 450
                time.sleep(0.20)
                payload = dict(version=1, sequence=2,
                               command=dict(op="cast", cast=cast(2, deadline)))
                host.stdin.write((json.dumps(payload) + "\n").encode())
                host.stdin.flush()
                selector = selectors.DefaultSelector()
                try:
                    selector.register(host.stdout, selectors.EVENT_READ)
                    assert not selector.select(0.08), "Valid deferred cast ended before its deadline"
                finally:
                    selector.close()
                expired = line(host, 1)
                assert expired["sequence"] == 2 and expired["outcome"] == "rejected", expired
                assert "expired" in expired["reason"].lower(), expired
                assert deadline <= expired["tick"] <= deadline + 150, expired
                observed = request(host, 3, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                sequence = 4
            elif nested:
                # Keep the request pending at an unsafe boundary, then cancel
                # before any callback is permitted to dispatch it.
                payload = dict(version=1, sequence=2, command=dict(op="cast", cast=cast(2, observed["tick"] + 400)))
                host.stdin.write((json.dumps(payload) + "\n").encode())
                host.stdin.flush()
                time.sleep(0.05)
                host.stdin.write((json.dumps(dict(version=1, sequence=3, command=dict(op="stop"))) + "\n").encode())
                host.stdin.flush()
                replies = [line(host), line(host)]
                assert {r["sequence"] for r in replies} == {2, 3}, replies
                assert all(r["outcome"] != "events_dispatched" for r in replies), replies
                observed = request(host, 4, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                sequence = 5
            elif not enable:
                blocked = request(host, 2, "cast", cast=cast(2, observed["tick"] + 400))
                assert blocked["outcome"] == "rejected", blocked
                observed = request(host, 3, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                sequence = 4
            else:
                for sequence, slot in [(2, 2), (3, 3)]:
                    observed = request(host, sequence, "cast", cast=cast(slot, observed["tick"] + 400))
                    assert observed["outcome"] == "events_dispatched", observed
                replay = request(host, 3, "cast", cast=cast(2, observed["tick"] + 400))
                assert replay["outcome"] == "rejected", replay
                expired = request(host, 4, "cast", cast=cast(2, 1))
                assert expired["outcome"] == "rejected", expired
                observed = request(host, 5, "observe")
                assert "down=2 up=2" in observed["reason"], observed
                sequence = 6
            # Stop permanently disarms this helper, including helpers launched
            # with --enable-casts. A fresh sequence and deadline cannot rearm it.
            stopped = request(host, sequence, "stop")
            assert stopped["outcome"] == "stopped", stopped
            sequence += 1
            for slot in [2, 3]:
                blocked = request(host, sequence, "cast",
                                  cast=cast(slot, stopped["tick"] + 400))
                assert blocked["outcome"] == "rejected", blocked
                assert "enable-casts" in blocked["reason"], blocked
                stopped = blocked
                sequence += 1
            observed = request(host, sequence, "observe")
            expected = 2 if enable and not nested else 0
            assert f"down={expected} up={expected}" in observed["reason"], observed
            stopped = request(host, sequence + 1, "shutdown")
            assert stopped["outcome"] == "stopped", stopped
            host.wait(timeout=5)
            assert host.returncode == 0
            final = line(fixture, 12)
            fixture.wait(timeout=3)
            expected = 2 if enable and not nested else 0
            assert final["down"] == expected and final["up"] == expected, final
            assert fixture.returncode == 0
            print(f"passed: nested={nested} enable={enable} expire={expire} "
                  f"stop_disarmed=True paired_events={expected}", flush=True)
        except Exception:
            errors.seek(0)
            print(errors.read()[-8000:], flush=True)
            raise
        finally:
            for process in [host, fixture]:
                if process and process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)


def main():
    wine = shutil.which("wine64") or shutil.which("wine")
    assert wine and os.environ.get("DISPLAY"), "Requires Wine and private Xvfb"
    assert os.environ.get("DCUO_NATIVE_ISOLATED") == "1", "Opt in to isolated fixture tests"
    with tempfile.TemporaryDirectory(prefix="dcuo-native-fixture-") as directory:
        env = os.environ.copy()
        env.update(WINEPREFIX=str(Path(directory) / "prefix"), WINEDEBUG="-all",
                   WINEDLLOVERRIDES="mscoree,mshtml=")
        subprocess.run([wine, "wineboot", "-u"], env=env, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, check=True, timeout=45)
        try:
            run_case(env, wine)
            run_case(env, wine, nested=True)
            run_case(env, wine, nested=True, expire=True)
            run_case(env, wine, enable=False)
        finally:
            subprocess.run(["wineserver", "-k"], env=env, check=False, timeout=10)


if __name__ == "__main__":
    main()
