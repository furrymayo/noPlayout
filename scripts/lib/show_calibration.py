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
        probe.capture(api.port, api.token, ch, again)
        fraction = probe.baseline_fraction(probe.decode(again), images[ch], (0, 0, 480, 270))
        measured[ch] = fraction
        if fraction < .95:
            raise driver.Failure("two real empty captures do not compare as transparent")
    empty()
    (out / "baseline-test.json").write_text(json.dumps({"emptyMatchFraction": measured}, indent=2) + "\n")
    return images


def calibrate(driver, api, document, baseline, out):
    probe = driver.probe
    graphics, images = {}, {}
    expected = driver.Expected()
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
                path = out / f"calibrate-{number}-step{step}.jpg"
                probe.capture(api.port, api.token, ch, path)
                image = probe.decode(path)
                box = probe.bounding_box(image, baseline[ch])
                if name not in graphics:
                    manifest = api.call("GET", f'/api/v1/library/{item["graphic"]["id"]}')["manifest"]
                    graphics[name] = {"manifestId": manifest["id"], "manifestVersion": manifest.get("version"),
                                      "versionHash": item["graphic"]["versionHash"], "channel": ch, "samples": []}
                graphics[name]["samples"].append({"takeId": number, "step": step, "changedBox": box})
                images[number] = image
            op = ("clear-all",)
            driver.execute_api(api, op)
            expected.apply(op)
            driver.poll(api, expected, time.monotonic() + 3)
        for value in graphics.values():
            boxes = [s["changedBox"] for s in value["samples"]]
            value["changedBox"] = (min(b[0] for b in boxes), min(b[1] for b in boxes),
                                   max(b[2] for b in boxes), max(b[3] for b in boxes))
        score = images[10]
        rgb = tuple(bytes.fromhex("b3202a"))
        color_box = probe.largest_rectangle([[probe.close(p, rgb, 35) for p in row] for row in score])
        if (color_box[2] - color_box[0]) * (color_box[3] - color_box[1]) < 4:
            raise driver.Failure("scorebug never draws a usable homeColor region")
        result = {"schemaVersion": 1, "monitorSize": [480, 270], "coordinates": "x0,y0,x1,y1; exclusive end",
                  "baselineTolerance": 12, "transparentMinimum": .95, "drawnMaximumExclusive": .60,
                  "graphics": graphics, "homeColor": {"value": "#b3202a", "tolerance": 35, "region": color_box,
                  "calibrationFraction": probe.color_fraction(score, color_box, "#b3202a")}}
        result["method"] = "measured boxes only; runtime per-checkpoint occlusion exclusion with 4 px erosion"
        (out / "basketball-regions.json").write_text(json.dumps(result, indent=2) + "\n")
        print("PASS diagnostic calibration (not an acceptance run)", flush=True)
    finally:
        driver.execute_api(api, ("clear-all",))
