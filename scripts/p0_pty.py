"""Exercise the shared P0 inputs in real Unix terminal sessions."""

from pty_smoke import ESC, F1, F3, F5, F7, F9, F10, SHIFT_F7, PtySession


def check_title(session, address, editing, *, ready=None):
    rows = session.wait_for_screen(ready or address, f"missing {ready or address}").lines()
    title = rows[0]
    if address not in title or ("EDITMODE" in title) != editing:
        session.fail(f"unexpected cursor or transaction state: {title}")


def replay(binary, directory, cases):
    for case in cases:
        name = case["name"]
        source = directory / f"{name}.bin"
        original, stamp = source.read_bytes(), source.stat().st_mtime_ns
        expected = (directory / f"{name}.out").read_bytes()
        if case.get("check_read_only"):
            with PtySession(binary, source, f"P0 {name} read-only", read_only=True) as session:
                session.send(F3, "refuse editing")
                check_title(session, "00000000", False, ready="the document is open read-only")
                session.expect_current_frame(b"FRO", "read-only access changed")
                session.send(F10, "leave read-only view", expect_exit=True)
                session.finish()
                session.expect_file(original, mtime_ns=stamp)

        options = ("--mode", "hex", "--kbd-flush", "off")
        if "commands" in case:
            options += ("--macro", f"{name}.json")
        with PtySession(binary, source, f"P0 {name}", editor_options=options) as session:
            if "commands" in case:
                check_title(session, case["title"], case["save"], ready=f"Replayed {case['commands']} commands")
                if case["check_read_only"]:
                    session.expect_current_frame(b"FWO EDITMODE", "missing write access")
                    session.send(F1, "open edit Help", expect_output=b"[HexEdit]")
                    session.send(ESC, "return to pending edit")
                    check_title(session, case["title"], True)
            else:
                for index, offset in enumerate(case["hits"]):
                    if index and "goto_before_repeat" in case:
                        target = case["goto_before_repeat"]
                        session.send(F5 + f"{target:X}\r".encode(), "move away from the last hit")
                        check_title(session, f"{target:08X}", False)
                    keys = SHIFT_F7 if index else F7 + bytes(case["pattern"]).hex().upper().encode() + b"\r"
                    session.send(keys, "repeat search" if index else "search for exact bytes")
                    check_title(session, f"{offset:08X}", False)
            session.expect_file(original, mtime_ns=stamp)
            if case.get("save"):
                session.send(F9, "commit the pending transaction", commit_path=source, expect_output=b"Quit")
                session.expect_current_frame(b"FUO", "missing saved access token")
                session.expect_file(expected)
            session.send(F10, "leave the editor", expect_exit=True)
            session.finish()
            session.expect_file(expected, mtime_ns=None if case.get("save") else stamp)

        if case.get("reopen"):
            with PtySession(binary, source, f"P0 {name} reopen") as session:
                marker = expected[:4].hex(" ").upper()
                if "EDITMODE" in session.wait_for_screen(marker, "reopened bytes missing").lines()[0]:
                    session.fail("the reopened transaction is still active")
                session.expect_current_frame(b"FRO", "reopen did not reset the access token")
                session.send(F10, "leave the reopened file", expect_exit=True)
                session.finish()
                session.expect_file(expected)
        print(f"PASS: Unix PTY {name} ({', '.join(case['scenarios'])})")
