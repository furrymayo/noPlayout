# Basketball acceptance references

`basketball-s1.show.json` is the schema-v2 S1 preset: the same rundown, graphics and targets
as `basketball.show.json`, with nine show variables, Scorebug links and hidden own-clock actions.
The Game clock keeps tenths under a minute on. The 30-second Shot clock keeps it off,
so its panel value and reset labels read 18 and 30, not 18.0 and 30.0.
The original v1 show and rendered references remain unchanged.

These are the kit's own rendered fixtures, not changes to the byte-identical
Basketball graphic packages. `basketball-regions.json` pins every crop's 480×270
source coordinates (exclusive end), tolerance 20 per RGB component and minimum
95% match. `show-kit.py --check-paths` requires every declared PNG in the kit.

The PNGs are lossless crops of real program JPEGs decoded by macOS `sips`.
Sponsor, scorebug, lower thirds, ticker and timeout come from the retained
R3 fix-1 calibration-2 samples. Matchup steps 18/19 come from that calibration's
real 30-step final-api-1 show samples, at the same checkpoints with the same
composited layers. No crop was synthesized from the graphic source. The evidence
home is card t_d0d66944, round3/f-evidence/fix-1; review and repeat evidence is in
round3/f-evidence/fix-2. This file intentionally contains no host-local paths.

The C3 scorebug additionally binds the home-score digit and clock clusters;
whole-scorebug agreement alone cannot prove addPoints. Ticker samples bind both
the exclusive label region and the topmost item-text region used by its action
comparison. Other exclusive rectangles retain the existing runtime occlusion
rule. C2's clock is running, so that scorebug is not a static reference assertion.

`--recalibrate-references` is API-only. It runs the real 30-step show once and
writes same-coordinate PNG candidates to the chosen results folder. It never
updates this directory. Follow the cross-host instructions in kit `SHOW.md`;
reference replacement requires review, not an automatic acceptance retry.
