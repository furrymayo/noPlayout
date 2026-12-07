## Spins per minute by trigger (active renderer, steady window)

| row | variant | round-up | min | hint+ | hint0 | fallback | probe | all | spin share of hint+ pumps | seconds with a spin |
|---|---|---|---|---|---|---|---|---|---|---|
| s1b-1080p60000-A-tc-pacer+pin+hintceil | tc-pacer+pin+hintceil | on | 9.53 | 0.0 | 31.91 | 0.0 | 0.0 | **31.91** | - (0/0) | 208/572 (36.4 %) |
| s1b-1080p60000-A-tc-pacer+pin+nohintceil | tc-pacer+pin+nohintceil | off | 9.53 | 0.0 | 32.12 | 0.0 | 0.0 | **32.12** | - (0/0) | 210/572 (36.7 %) |

## Pumps per minute by trigger (active renderer)

| row | hint+ | hint0 | fallback | probe | all |
|---|---|---|---|---|---|
| s1b-1080p60000-A-tc-pacer+pin+hintceil | 0.0 | 17773.2 | 0.0 | 0.0 | 17773.2 |
| s1b-1080p60000-A-tc-pacer+pin+nohintceil | 0.0 | 17761.6 | 0.1 | 0.0 | 17761.7 |

## Spun hint+ pumps: the hint and where the pump started (active renderer)

| row | spin lines | hint ms histogram | start vs asked+hint, us (p10 / median / p90) | took median / max us | deferred by the guard |
|---|---|---|---|---|---|

## D-038 row metrics (first-air judge)

| row | pass | failures | repeats (cap) | skips | events | step errors (judged) | lag band ms (limit) | tc errors | arrival gaps (max ms) | late begin-frame lines | deferred-pump paints |
|---|---|---|---|---|---|---|---|---|---|---|---|
| s1b-1080p60000-A-tc-pacer+pin+hintceil | True | - | 0 (3) | 0 | 0 | 0 (0) | 1.7165 (4.171) | 0 | 0 (18.1) | 0 | 21 |
| s1b-1080p60000-A-tc-pacer+pin+nohintceil | True | - | 2 (3) | 0 | 1 | 1 (0) | 0.73325 (4.171) | 0 | 0 (22.7) | 0 | 19 |

## Standby renderer (for reference)

| row | spins/min | hint+ | hint0 | fallback | probe |
|---|---|---|---|---|---|
| s1b-1080p60000-A-tc-pacer+pin+hintceil (b) | 4.51 | 0.0 | 1.15 | 3.36 | 0.0 |
| s1b-1080p60000-A-tc-pacer+pin+nohintceil (b) | 5.57 | 0.0 | 1.58 | 4.0 | 0.0 |
