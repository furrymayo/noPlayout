#!/usr/bin/env python3
"""M6-Mac format/load launcher, sharing S's lifecycle and sampler. Python 3.9 stdlib."""
import argparse
import json
import math
from pathlib import Path
import time

import s1_common as common
import format_load


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('row', nargs='?', choices=tuple(format_load.ROWS))
    parser.add_argument('--minutes', type=float, default=30)
    parser.add_argument('--mode', choices=('A', 'B'), default='A')
    parser.add_argument('--clock-drive', choices=('api', 'show-variable'), default='show-variable')
    parser.add_argument('--seed', type=int)
    parser.add_argument('--out', type=Path)
    parser.add_argument('--plan', action='store_true', help='print the row plan; launch nothing')
    parser.add_argument('--sampling-only', action='store_true', help='omit NDI reference/receivers; cannot pass')
    parser.add_argument('--engine-only', action='store_true', help='omit desktop app; cannot pass')
    parser.add_argument('--reference-m2', action='store_true', help='operator declares post-M5 reference M2 run; never use on Studio')
    args = parser.parse_args()
    if not math.isfinite(args.minutes) or args.minutes * 60 < 10:
        parser.error('--minutes must be finite and at least 1/6 (10 seconds)')
    if args.row is None:
        if args.plan:
            parser.error('a row is required with --plan')
        rows = list(format_load.ROWS)
        print('M6-Mac format/load: select one row (30 minutes by default).')
        for index, row in enumerate(rows, 1):
            print('%d. %s' % (index, row))
        try:
            choice = int(input('Row: '))
            if not 1 <= choice <= len(rows):
                raise ValueError('row outside menu')
            args.row = rows[choice - 1]
        except (ValueError, EOFError):
            parser.error('select a row number or pass a row argument')
    plan = format_load.make_plan(args.row, args.mode, args.minutes * 60)
    if args.plan:
        print(json.dumps(plan, indent=2))
        return 0
    if args.out is None:
        stamp = time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())
        args.out = common.ROOT / 'results' / ('host-' + stamp + '-m6-formats-load') / args.row
    runner = common.load('m6_soak_runner', 'scripts/lib/soak-run.py')
    return runner.run(args, format_plan=plan)


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except Exception as error:
        print('Format/load startup stopped: ' + type(error).__name__, flush=True)
        raise SystemExit(1)
