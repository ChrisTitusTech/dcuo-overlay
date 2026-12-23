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
PROTOCOL_VERSION = 10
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
    payload = dict(version=PROTOCOL_VERSION, sequence=sequence, command=dict(op=command, **fields))
    host.stdin.write((json.dumps(payload) + "\n").encode())
    host.stdin.flush()
    response = line(host)
    identity = response.get("host")
    assert identity and identity["process_id"] and identity["created"], response
    prior = getattr(host, "native_identity", identity)
    assert identity == prior, response
    host.native_identity = identity
    return response


def cast(slot, tick, auto_target=False):
    rule = dict(id=1, name="Synthetic", enabled=True, priority=0,
                predicate="TargetHostile", action=dict(kind={"Ability": slot},
                primitive="Tap", keys=[str(slot)], duration_ms=0,
                contract_revision=1, targeted=True), trigger="OncePerEntry",
                enter_range=2400.0, exit_range=2450.0, hard_range=2400.0,
                uncertainty=25.0, dwell_ms=0, minimum_interval_ms=50)
    return dict(slot="two" if slot == 2 else "three", rule_id=1,
                deadline_tick=tick, config=dict(enabled=True, auto_target=auto_target, rules=[rule]),
                context=dict(session=1, generation=0, world=65536, pawn=131072,
                owner=1, target=196608, target_id=2, target_index=1))


def run_case(env, wine, nested=False, enable=True, expire=False,
             targeting=False, select=False, guard=False, fail_slot=None,
             background=False, allow_background=False):
    fixture = host = sink = None
    with tempfile.TemporaryFile(mode="w+") as errors:
        try:
            args = [wine, str(BIN / "dcuo-native-fixture.exe"), "--lifetime-ms", "8000"]
            if nested:
                args.append("--nested-only")
            if guard:
                args.append("--guard")
            if fail_slot is not None:
                args.append("--fail-after-down")
            fixture = subprocess.Popen(args, env=env, stdout=subprocess.PIPE,
                                       stderr=errors, bufsize=0)
            target = line(fixture, 20)
            assert target["fixture"] and target["pid"] and target["tid"] and target["xid"]
            dll = "Z:" + str(BIN / "dcuo_native_bridge.dll").replace("/", "\\")
            args = [wine, str(BIN / "dcuo-native-host.exe"), "--dll", dll,
                    "--xid" if not nested else "--pid", str(target["xid"] if not nested else target["pid"]), "--fixture"]
            if background:
                sink = subprocess.Popen(
                    [wine, str(BIN / "dcuo-native-fixture.exe"), "--focus-sink",
                     "--lifetime-ms", "15000"], env=env, stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                sink_target = line(sink, 20)
                assert sink_target["pid"] != target["pid"]

                def assert_sink_foreground():
                    sink.stdin.write(b"foreground\n")
                    sink.stdin.flush()
                    foreground = line(sink)
                    assert foreground["foreground_pid"] == sink_target["pid"], foreground
                    assert foreground["foreground_hwnd"] == sink_target["hwnd"], foreground

                assert_sink_foreground()
            if allow_background:
                args.append("--allow-background")
            if enable:
                args.append("--enable-casts")
            if targeting:
                args.append("--enable-targeting")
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
            assert "target_selections=0" in observed["reason"], observed
            operation = "select_target" if select else "cast"
            expected_down = expected_up = 0
            if background:
                assert_sink_foreground()
                outcome = request(host, 2, operation,
                                  cast=cast(2, observed["tick"] + 400, auto_target=select))
                assert_sink_foreground()
                expected = ("target_selected" if select else "events_dispatched") if allow_background else "guarded"
                assert outcome["outcome"] == expected, outcome
                observed = request(host, 3, "observe")
                expected_down = expected_up = int(allow_background and not select)
                assert f"down={expected_down} up={expected_up}" in observed["reason"], observed
                assert f"target_selections={int(allow_background and select)}" in observed["reason"], observed
                sequence = 4
            elif guard:
                guarded = request(host, 2, operation,
                                  cast=cast(2, observed["tick"] + 400, auto_target=select))
                assert guarded["outcome"] == "guarded", guarded
                observed = request(host, 3, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                assert "target_selections=0" in observed["reason"], observed
                sequence = 4
            elif fail_slot is not None:
                failed = request(host, 2, "cast",
                                 cast=cast(fail_slot, observed["tick"] + 400))
                assert failed["outcome"] == "rejected", failed
                # The mandatory paired release happens once even when Down
                # returns failure. Neither event may be retried afterward.
                time.sleep(0.10)
                observed = request(host, 3, "observe")
                assert "down=1 up=1" in observed["reason"], observed
                time.sleep(0.10)
                observed = request(host, 4, "observe")
                assert "down=1 up=1" in observed["reason"], observed
                expected_down = expected_up = 1
                sequence = 5
            elif expire:
                assert nested and (targeting if select else enable) and not observed["proof"]["top_level"], observed
                # Submit a still-valid request with some of its original budget
                # already consumed. Repeated unsafe callbacks must preserve this
                # absolute deadline rather than restarting it on each deferral.
                deadline = observed["tick"] + 450
                time.sleep(0.20)
                payload = dict(version=PROTOCOL_VERSION, sequence=2,
                               command=dict(op=operation, cast=cast(2, deadline, auto_target=select)))
                host.stdin.write((json.dumps(payload) + "\n").encode())
                host.stdin.flush()
                selector = selectors.DefaultSelector()
                try:
                    selector.register(host.stdout, selectors.EVENT_READ)
                    assert not selector.select(0.08), "Valid deferred cast ended before its deadline"
                finally:
                    selector.close()
                expired = line(host, 1)
                assert expired["sequence"] == 2 and expired["outcome"] == "guarded", expired
                assert "expired" in expired["reason"].lower(), expired
                assert deadline <= expired["tick"] <= deadline + 150, expired
                observed = request(host, 3, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                sequence = 4
            elif nested:
                # Keep the request pending at an unsafe boundary, then cancel
                # before any callback is permitted to dispatch it.
                payload = dict(version=PROTOCOL_VERSION, sequence=2, command=dict(op=operation, cast=cast(2, observed["tick"] + 400, auto_target=select)))
                host.stdin.write((json.dumps(payload) + "\n").encode())
                host.stdin.flush()
                time.sleep(0.05)
                host.stdin.write((json.dumps(dict(version=PROTOCOL_VERSION, sequence=3, command=dict(op="stop"))) + "\n").encode())
                host.stdin.flush()
                replies = [line(host), line(host)]
                assert {r["sequence"] for r in replies} == {2, 3}, replies
                assert all(r["outcome"] not in ["events_dispatched", "target_selected"] for r in replies), replies
                observed = request(host, 4, "observe")
                assert "down=0 up=0" in observed["reason"], observed
                sequence = 5
            elif select:
                selected = request(host, 2, "select_target",
                                   cast=cast(2, observed["tick"] + 400, auto_target=True))
                if targeting:
                    assert selected["outcome"] == "target_selected", selected
                    assert selected["proof"]["callback_thread"] == target["tid"], selected
                    assert selected["proof"]["top_level"], selected
                    duplicate = request(host, 3, "select_target",
                                        cast=cast(2, selected["tick"] + 400, auto_target=True))
                    assert duplicate["outcome"] == "rejected", duplicate
                    blocked = request(host, 4, "cast", cast=cast(2, duplicate["tick"] + 400))
                    assert blocked["outcome"] == "rejected", blocked
                    assert "enable-casts" in blocked["reason"], blocked
                    observed = request(host, 5, "observe")
                    sequence = 6
                else:
                    assert selected["outcome"] == "rejected", selected
                    assert "enable-targeting" in selected["reason"], selected
                    observed = request(host, 3, "observe")
                    sequence = 4
                assert "down=0 up=0" in observed["reason"], observed
                assert f"target_selections={int(targeting)}" in observed["reason"], observed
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
                assert expired["outcome"] == "guarded", expired
                observed = request(host, 5, "observe")
                assert "down=2 up=2" in observed["reason"], observed
                expected_down = expected_up = 2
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
            blocked = request(host, sequence, "select_target",
                              cast=cast(2, stopped["tick"] + 400, auto_target=True))
            assert blocked["outcome"] == "rejected", blocked
            assert "enable-targeting" in blocked["reason"], blocked
            sequence += 1
            observed = request(host, sequence, "observe")
            assert f"down={expected_down} up={expected_up}" in observed["reason"], observed
            selections = int(select and targeting and not nested and not guard
                             and (not background or allow_background))
            assert f"target_selections={selections}" in observed["reason"], observed
            stopped = request(host, sequence + 1, "shutdown")
            assert stopped["outcome"] == "stopped", stopped
            host.wait(timeout=5)
            assert host.returncode == 0
            final = line(fixture, 12)
            fixture.wait(timeout=3)
            assert final["down"] == expected_down and final["up"] == expected_up, final
            assert final["target_selections"] == selections, final
            assert fixture.returncode == 0
            print(f"passed: nested={nested} enable={enable} expire={expire} "
                  f"targeting={targeting} select={select} stop_disarmed=True "
                  f"guard={guard} fail_slot={fail_slot} background={background} "
                  f"allow_background={allow_background} down={expected_down} "
                  f"up={expected_up} target_selections={selections}", flush=True)
        except Exception:
            errors.seek(0)
            print(errors.read()[-8000:], flush=True)
            raise
        finally:
            for process in [host, fixture, sink]:
                if process and process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)


def activity(tick):
    return dict(deadline_tick=tick, context=dict(session=1, generation=0,
                world=65536, pawn=131072, owner=1, target=0,
                target_id=0, target_index=0))


def run_activity_case(env, wine, enable=True, background=False,
                      allow_background=False, guard=False, fail=False,
                      nested=False, expire=False, delay_ms=0):
    fixture = host = sink = None
    with tempfile.TemporaryFile(mode="w+") as errors:
        try:
            args = [wine, str(BIN / "dcuo-native-fixture.exe"),
                    "--lifetime-ms", "8000"]
            if delay_ms:
                args.extend(["--delay-activity-ms", str(delay_ms)])
            for enabled, flag in [(guard, "--guard"), (fail, "--fail-activity"),
                                  (nested, "--nested-only")]:
                if enabled:
                    args.append(flag)
            fixture = subprocess.Popen(args, env=env, stdout=subprocess.PIPE,
                                       stderr=errors, bufsize=0)
            target = line(fixture, 20)
            assert target["fixture"] and target["pid"] and target["tid"]
            if background:
                sink = subprocess.Popen(
                    [wine, str(BIN / "dcuo-native-fixture.exe"), "--focus-sink",
                     "--lifetime-ms", "15000"], env=env, stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                sink_target = line(sink, 20)

                def assert_sink_foreground():
                    sink.stdin.write(b"foreground\n")
                    sink.stdin.flush()
                    foreground = line(sink)
                    assert foreground["foreground_pid"] == sink_target["pid"], foreground
                    assert foreground["foreground_hwnd"] == sink_target["hwnd"], foreground

                assert_sink_foreground()
            dll = "Z:" + str(BIN / "dcuo_native_bridge.dll").replace("/", "\\")
            args = [wine, str(BIN / "dcuo-native-host.exe"), "--dll", dll,
                    "--pid" if nested else "--xid",
                    str(target["pid"] if nested else target["xid"]), "--fixture"]
            if enable:
                args.append("--enable-activity")
            if allow_background:
                args.append("--allow-background")
            host = subprocess.Popen(args, env=env, stdin=subprocess.PIPE,
                                    stdout=subprocess.PIPE, stderr=errors, bufsize=0)
            hello = line(host)
            assert hello["identity"]["process_id"] == target["pid"], hello
            observed = request(host, 1, "observe")
            assert "activity=0" in observed["reason"], observed
            expected_count = 0
            sequence = 2
            if nested:
                deadline = observed["tick"] + 450
                if expire:
                    time.sleep(0.20)
                payload = dict(version=PROTOCOL_VERSION, sequence=2,
                               command=dict(op="activity", activity=activity(deadline)))
                host.stdin.write((json.dumps(payload) + "\n").encode())
                host.stdin.flush()
                if expire:
                    selector = selectors.DefaultSelector()
                    try:
                        selector.register(host.stdout, selectors.EVENT_READ)
                        assert not selector.select(0.08), "Deferred activity ended early"
                    finally:
                        selector.close()
                    expired = line(host, 1)
                    assert expired["outcome"] == "guarded", expired
                    assert "expired" in expired["reason"].lower(), expired
                    assert deadline <= expired["tick"] <= deadline + 150, expired
                    sequence = 3
                else:
                    time.sleep(0.05)
                    host.stdin.write((json.dumps(dict(version=PROTOCOL_VERSION, sequence=3,
                                     command=dict(op="stop"))) + "\n").encode())
                    host.stdin.flush()
                    replies = [line(host), line(host)]
                    assert {r["sequence"] for r in replies} == {2, 3}, replies
                    assert all(r["outcome"] != "activity_recorded" for r in replies), replies
                    sequence = 4
            else:
                if background:
                    assert_sink_foreground()
                checked = request(host, sequence, "check_activity",
                                  activity=activity(observed["tick"] + 400))
                # A check must never call the activity entrypoint.
                sequence += 1
                observed = request(host, sequence, "observe")
                assert "activity=0" in observed["reason"], observed
                sequence += 1
                delivered = request(host, sequence, "activity",
                                    activity=activity(observed["tick"] + 400))
                replay_sequence = sequence
                sequence += 1
                if not enable:
                    assert checked["outcome"] == "observed", checked
                    assert delivered["outcome"] == "guarded", delivered
                    assert "not enabled" in delivered["reason"], delivered
                elif guard or (background and not allow_background):
                    assert checked["outcome"] == "rejected", checked
                    assert delivered["outcome"] == "guarded", delivered
                else:
                    assert checked["outcome"] == "observed", checked
                    expected_count = 1
                    assert delivered["outcome"] == ("rejected" if fail else "activity_recorded"), delivered
                    if not fail:
                        assert delivered["proof"]["callback_thread"] == target["tid"], delivered
                        assert delivered["proof"]["top_level"], delivered
                    else:
                        assert "unknown" in delivered["reason"].lower(), delivered
                replay = request(host, replay_sequence, "activity",
                                 activity=activity(delivered["tick"] + 400))
                assert replay["outcome"] == "rejected", replay
                # A failed postcondition means unknown delivery. Observation and
                # duplicate requests must never trigger an automatic repeat.
                time.sleep(0.15)
                observed = request(host, sequence, "observe")
                assert f"activity={expected_count}" in observed["reason"], observed
                sequence += 1
                time.sleep(0.15)
                if background:
                    assert_sink_foreground()
            stopped = request(host, sequence, "stop")
            assert stopped["outcome"] == "stopped", stopped
            sequence += 1
            blocked = request(host, sequence, "activity",
                              activity=activity(stopped["tick"] + 400))
            assert blocked["outcome"] == "guarded", blocked
            assert "not enabled" in blocked["reason"], blocked
            sequence += 1
            observed = request(host, sequence, "observe")
            assert f"activity={expected_count}" in observed["reason"], observed
            assert "down=0 up=0" in observed["reason"], observed
            assert "target_selections=0" in observed["reason"], observed
            stopped = request(host, sequence + 1, "shutdown")
            assert stopped["outcome"] == "stopped", stopped
            host.wait(timeout=5)
            assert host.returncode == 0
            final = line(fixture, 12)
            fixture.wait(timeout=3)
            assert final["activity"] == expected_count, final
            assert final["down"] == final["up"] == final["target_selections"] == 0, final
            assert fixture.returncode == 0
            print(f"passed activity: enable={enable} background={background} "
                  f"allow_background={allow_background} guard={guard} fail={fail} "
                  f"nested={nested} expire={expire} delay_ms={delay_ms} activity={expected_count}", flush=True)
        except Exception:
            errors.seek(0)
            print(errors.read()[-8000:], flush=True)
            raise
        finally:
            for process in [host, fixture, sink]:
                if process and process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)


def recovery(tick, retired):
    return dict(deadline_tick=tick, retired=retired, scope={"combat": ["two", "three"]},
                context=activity(tick)["context"])


def run_recovery_case(env, wine, activity_only=False):
    """A new host proves retirement and quiescence without original events."""
    fixture = old = host = None
    with tempfile.TemporaryFile(mode="w+") as errors:
        try:
            fixture = subprocess.Popen(
                [wine, str(BIN / "dcuo-native-fixture.exe"),
                 "--recovery-blocked", "--lifetime-ms", "8000"],
                env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=errors, bufsize=0)
            target = line(fixture, 20)
            dll = "Z:" + str(BIN / "dcuo_native_bridge.dll").replace("/", "\\")
            args = [wine, str(BIN / "dcuo-native-host.exe"), "--dll", dll,
                    "--xid", str(target["xid"]), "--fixture", "--enable-casts"]
            old = subprocess.Popen(args, env=env, stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, stderr=errors, bufsize=0)
            old_hello = line(old)
            retired = old_hello["host"]
            assert retired["process_id"] and retired["created"], old_hello
            request(old, 1, "observe")
            if activity_only:
                args[-1] = "--enable-activity"
            host = subprocess.Popen(args, env=env, stdin=subprocess.PIPE,
                                    stdout=subprocess.PIPE, stderr=errors, bufsize=0)
            hello = line(host)
            assert hello["host"] != retired, hello
            observed = request(host, 1, "observe")
            alive = request(host, 2, "recover",
                            recovery=recovery(observed["tick"] + 400, retired))
            assert alive["outcome"] == "guarded", alive
            stopped = request(old, 2, "shutdown")
            assert stopped["outcome"] == "stopped", stopped
            old.wait(timeout=5)
            assert old.returncode == 0
            observed = request(host, 3, "observe")
            blocked = request(host, 4, "recover",
                              recovery=recovery(observed["tick"] + 400, retired))
            assert blocked["outcome"] == "guarded", blocked
            fixture.stdin.write(b"ready\n")
            fixture.stdin.flush()
            assert line(fixture)["ready"]
            observed = request(host, 5, "observe")
            recovered = request(host, 6, "recover",
                                recovery=recovery(observed["tick"] + 400, retired))
            assert recovered["outcome"] == "recovered", recovered
            assert recovered["proof"]["callback_thread"] == target["tid"], recovered
            assert recovered["proof"]["top_level"], recovered
            limited = recovery(recovered["tick"] + 400, retired)
            limited["scope"] = "noncombat"
            checked = request(host, 7, "recover", recovery=limited)
            assert checked["outcome"] == ("recovered" if activity_only else "guarded"), checked
            replay = request(host, 7, "recover",
                             recovery=recovery(recovered["tick"] + 400, retired))
            assert replay["outcome"] == "rejected", replay
            observed = request(host, 8, "observe")
            for counter in ["down=0 up=0", "target_selections=0", "activity=0"]:
                assert counter in observed["reason"], observed
            for sequence, slot in [(9, 2), (10, 3)]:
                observed = request(host, sequence, "cast",
                                   cast=cast(slot, observed["tick"] + 400))
                expected = "rejected" if activity_only else "events_dispatched"
                assert observed["outcome"] == expected, observed
            stopped = request(host, 11, "stop")
            blocked = request(host, 12, "recover",
                              recovery=recovery(stopped["tick"] + 400, retired))
            assert blocked["outcome"] == "guarded", blocked
            observed = request(host, 13, "observe")
            casts = 0 if activity_only else 2
            assert f"down={casts} up={casts}" in observed["reason"], observed
            assert "target_selections=0" in observed["reason"], observed
            assert "activity=0" in observed["reason"], observed
            request(host, 14, "shutdown")
            host.wait(timeout=5)
            assert host.returncode == 0
            final = line(fixture, 12)
            fixture.wait(timeout=3)
            assert final["down"] == final["up"] == casts, final
            assert final["target_selections"] == final["activity"] == 0, final
            assert fixture.returncode == 0
            print(f"passed recovery: activity_only={activity_only}, alive/blocked guards, retirement, read-only proof, replay, casts, Stop", flush=True)
        except Exception:
            errors.seek(0)
            print(errors.read()[-8000:], flush=True)
            raise
        finally:
            for process in [host, old, fixture]:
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
            run_recovery_case(env, wine)
            run_recovery_case(env, wine, activity_only=True)
            run_case(env, wine)
            run_case(env, wine, nested=True)
            run_case(env, wine, nested=True, expire=True)
            run_case(env, wine, enable=False)
            run_case(env, wine, enable=False, targeting=True, select=True)
            run_case(env, wine, enable=False, targeting=True, select=True, nested=True)
            run_case(env, wine, enable=False, targeting=True, select=True, nested=True, expire=True)
            run_case(env, wine, enable=False, select=True)
            run_case(env, wine, guard=True)
            run_case(env, wine, enable=False, targeting=True, select=True, guard=True)
            run_case(env, wine, fail_slot=2)
            run_case(env, wine, fail_slot=3)
            for allow_background in [False, True]:
                run_case(env, wine, background=True, allow_background=allow_background)
                run_case(env, wine, enable=False, targeting=True, select=True,
                         background=True, allow_background=allow_background)
            run_activity_case(env, wine)
            run_activity_case(env, wine, delay_ms=600)
            run_activity_case(env, wine, enable=False)
            run_activity_case(env, wine, guard=True)
            run_activity_case(env, wine, fail=True)
            run_activity_case(env, wine, nested=True)
            run_activity_case(env, wine, nested=True, expire=True)
            for allow_background in [False, True]:
                run_activity_case(env, wine, background=True,
                                  allow_background=allow_background)
        finally:
            subprocess.run(["wineserver", "-k"], env=env, check=False, timeout=10)


if __name__ == "__main__":
    main()
