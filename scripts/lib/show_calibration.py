"""Diagnostic calibration only; never run automatically as an acceptance step."""
import json
import time

NAMES = {1: "sponsor", 2: "matchup", 10: "scorebug", 11: "lowerThird", 12: "lowerThird", 14: "ticker", 15: "timeout"}


def baselines(driver, api, out):
    probe = driver.probe
    def empty():
        state = api.call("GET", "/api/v1/playout")
        if any(c["onAir"] for c in state["channels"].values()):
            raise driver.Failure("baseline requires every channel empty")
        if any(c["test_pattern"] for c in api.call("GET", "/api/v1/health")["channels"]):
            raise driver.Failure("baseline requires test patterns off")
    empty()
    images, measured = {}, {}
    for ch in ("1", "2"):
        path = out / f"baseline-ch{ch}.jpg"
        probe.capture(api.port, api.token, ch, path)
        images[ch] = probe.decode(path)
        empty()
        again = out / f"baseline-repeat-ch{ch}.jpg"
        time.sleep(.5)
        probe.capture(api.port, api.token, ch, again)
        fraction = probe.baseline_fraction(probe.decode(again), images[ch], (0, 0, 480, 270))
        measured[ch] = fraction
        if fraction < .95:
            raise driver.Failure("two real empty captures do not compare as transparent")
    empty()
    (out / "baseline-test.json").write_text(json.dumps({"emptyMatchFraction": measured}, indent=2) + "\n")
    return images


def home_color_region(probe, image):
    rgb = tuple(bytes.fromhex("b3202a"))
    mask = [[probe.close(p, rgb, 35) for p in row] for row in image]
    # Measure a 150 px² sub-rectangle with the strongest color coverage, not a
    # single JPEG chroma block. Summed areas keep exhaustive selection cheap.
    integral = [[0] * 481 for _ in range(271)]
    for y, row in enumerate(mask):
        running = 0
        for x, value in enumerate(row):
            running += value
            integral[y + 1][x + 1] = integral[y][x + 1] + running
    best, count = None, 0
    for width, height in ((10, 15), (15, 10)):
        for y in range(271 - height):
            for x in range(481 - width):
                total = (integral[y + height][x + width] - integral[y][x + width]
                         - integral[y + height][x] + integral[y][x])
                rect = (x, y, x + width, y + height)
                if total > count or (total == count and (best is None or rect < best)):
                    best, count = rect, total
    if best is None or count / 150 < .50:
        raise probe.Failure("scorebug never draws a usable homeColor region of at least 150 pixels")
    return best


def action_measurement(probe, before, after, region, before_label, after_label):
    fraction = probe.changed_fraction(after, before, region)
    # Use half the measured effect, rounded down to 0.1 percentage point.
    # This is diagnostic calibration, never a run-time adaptive threshold.
    minimum = int(fraction * 500) / 1000
    if minimum <= 0:
        raise probe.Failure("custom action draws too little measurable change to calibrate")
    return {"region": region, "measuredFraction": round(fraction, 6), "minimumExclusive": minimum,
            "comparisonTolerance": 20, "beforeSample": before_label, "afterSample": after_label,
            "thresholdMethod": "half measured effect rounded down to 0.1 percentage point"}


def calibrate(driver, api, document, baseline, out):
    probe = driver.probe
    graphics, images, actions = {}, {}, {}
    expected = driver.Expected()

    def capture(number, label):
        ch, _ = driver.TARGETS[number]
        path = out / (label + ".jpg")
        probe.capture(api.port, api.token, ch, path)
        first = probe.decode(path)
        time.sleep(.5)
        probe.capture(api.port, api.token, ch, path)
        image = probe.decode(path)
        if probe.baseline_fraction(image, first, (0, 0, 480, 270)) < .95:
            raise driver.Failure("diagnostic calibration picture did not settle")
        return image

    def action(number, name, payload):
        op = ("action", number, name, payload)
        driver.execute_api(api, op)
        driver.poll(api, expected, time.monotonic() + 3)
        time.sleep(.7)

    try:
        for number in (1, 2, 10, 11, 12, 14, 15):
            ch, _ = driver.TARGETS[number]
            item = next(i for i in document["items"] if i["takeId"] == number)
            name = NAMES[number]
            for op in [("cue", number), ("take", number)]:
                driver.execute_api(api, op)
                expected.apply(op)
                driver.poll(api, expected, time.monotonic() + 3)
            # Measure both steps of matchup: either can be on air in the show.
            steps = [0, 1] if number == 2 else [0]
            for step in steps:
                if step:
                    op = ("next-step", number)
                    driver.execute_api(api, op)
                    expected.apply(op)
                    driver.poll(api, expected, time.monotonic() + 3)
                time.sleep(1.2)
                image = capture(number, f"calibrate-{number}-step{step}")
                box = probe.bounding_box(image, baseline[ch])
                if name not in graphics:
                    manifest = api.call("GET", f'/api/v1/library/{item["graphic"]["id"]}')["manifest"]
                    graphics[name] = {"manifestId": manifest["id"], "manifestVersion": manifest.get("version"),
                                      "versionHash": item["graphic"]["versionHash"], "channel": ch, "samples": []}
                graphics[name]["samples"].append({"takeId": number, "step": step, "changedBox": box})
                images[number] = image
            if number == 10:
                action(10, "startClock", {})
                before = capture(10, "calibrate-scorebug-before")
                action(10, "addPoints", {"team": "home", "points": 2})
                action(10, "stopClock", {})
                action(10, "setClock", {"gameClock": "7:43"})
                after = capture(10, "calibrate-scorebug-after")
                region = probe.exclusive_region(graphics["scorebug"]["samples"][0]["changedBox"], [])
                actions["scorebug"] = action_measurement(probe, before, after, region,
                    "calibrate-scorebug-before.jpg", "calibrate-scorebug-after.jpg")
            if number == 14:
                before = image
                action(14, "nextItem", {})
                after = capture(14, "calibrate-ticker-after")
                # Ticker is above the scorebug (layer 5 vs 1). The largest region
                # excluding the scorebug contains only its fixed label, not item text.
                # Its action oracle uses the measured topmost ticker interior instead;
                # the separate presence/leak oracle keeps the usual occlusion rule.
                region = probe.exclusive_region(box, [])
                actions["ticker"] = action_measurement(probe, before, after, region,
                    "calibrate-14-step0.jpg", "calibrate-ticker-after.jpg")
            op = ("clear-all",)
            driver.execute_api(api, op)
            expected.apply(op)
            driver.poll(api, expected, time.monotonic() + 3)
        for value in graphics.values():
            boxes = [s["changedBox"] for s in value["samples"]]
            value["changedBox"] = (min(b[0] for b in boxes), min(b[1] for b in boxes),
                                   max(b[2] for b in boxes), max(b[3] for b in boxes))
        score = images[10]
        color_box = home_color_region(probe, score)
        result = {"schemaVersion": 1, "monitorSize": [480, 270], "coordinates": "x0,y0,x1,y1; exclusive end",
                  "baselineTolerance": 12, "transparentMinimum": .95, "drawnMaximumExclusive": .60,
                  "exclusiveMinimumArea": 200, "homeColorMinimumArea": 150,
                  "actionChanges": actions,
                  "graphics": graphics, "homeColor": {"value": "#b3202a", "tolerance": 35, "region": color_box,
                  "calibrationFraction": probe.color_fraction(score, color_box, "#b3202a")}}
        result["method"] = "measured boxes only; runtime per-checkpoint occlusion exclusion with 4 px erosion"
        (out / "basketball-regions.json").write_text(json.dumps(result, indent=2) + "\n")
        print("PASS diagnostic calibration (not an acceptance run)", flush=True)
    finally:
        driver.execute_api(api, ("clear-all",))
