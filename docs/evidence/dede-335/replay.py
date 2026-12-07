"""Generate a DeDe MAP via the native Names panel from authored annotations."""

import argparse
import shutil
import sys
import time
from pathlib import Path


def main():
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument('--project', type=Path, required=True)
    options.add_argument('--binary', type=Path, required=True)
    options.add_argument('--fixture', type=Path, required=True)
    options.add_argument('--output', type=Path, required=True)
    args = options.parse_args()
    sys.path.insert(0, str(args.project.resolve() / 'scripts'))
    from pty_smoke import ESC, F2, HEIGHT, WIDTH, PtySession
    from terminal_screen import TerminalScreen

    def expect(session, text):
        until = time.monotonic() + 6
        while time.monotonic() < until:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            if any(text in line for line in screen.lines()):
                return
            session.read_available(0.025)
        session.fail(f'Expected {text!r}')

    target = args.output.resolve()
    target.mkdir()
    executable = target / 'probe.exe'
    shutil.copyfile(args.fixture, executable)
    source = target / 'input.namet'
    annotations = (b'.00401001  Probe@Open\r\n.00401001 *->Notify\r\n'
                   b'.00401002 *->Caller\r\n.00401003 **Button\r\n')
    source.write_bytes(annotations)
    source_mtime = source.stat().st_mtime_ns
    pe_bytes, pe_mtime = executable.read_bytes(), executable.stat().st_mtime_ns
    report = target / 'probe.dede.map'
    checked = target / 'checked.namet'
    f12, shift_f12 = b'\x1b[24~', b'\x1b[24;2~'
    with PtySession(args.binary.resolve(), executable, 'Cross-reader MAP fixture', read_only=True) as session:
        session.send(f12, 'Open Names')
        session.send(f12 + source.name.encode() + b'\r', 'Review the authored annotations')
        expect(session, '4 records')
        session.send(F2, 'Import the reviewed names and comments')
        session.send(shift_f12 + report.name.encode() + b'\r', 'Export DeDe MAP', commit_path=report)
        session.send(shift_f12 + checked.name.encode() + b'\r', 'Export NAMET for verification',
                     commit_path=checked)
        if checked.read_bytes() != annotations:
            session.fail('The selected names and references changed in NAMET')
        session.send(ESC, 'Close Names')
        session.send(ESC, 'Review pending metadata')
        session.send(b'd', 'Discard isolated test metadata', expect_exit=True)
        session.finish()
        session.expect_file(pe_bytes, mtime_ns=pe_mtime)
    if source.read_bytes() != annotations or source.stat().st_mtime_ns != source_mtime:
        raise ValueError('The NAMET input changed')
    print('PASS: native Names exported one handler and three references, preserving both inputs')


if __name__ == '__main__':
    main()
