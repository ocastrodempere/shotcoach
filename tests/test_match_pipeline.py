import json
import math

import cv2
import pytest

from shotcoach.match import process_match, shot_type_for, xfg_for, zone_for
from tests.synthetic_match import make_match_clip


@pytest.fixture(scope="module")
def analysed(tmp_path_factory):
    tmp = tmp_path_factory.mktemp("match")
    clip = tmp / "synthetic-match.mp4"
    truth = make_match_clip(clip)
    config = {
        "rim": truth["rim"],
        "paint": truth["paint"],
        "detector": "hsv",
        "teams": {
            "home": {"name": "CB Prat", "short": "PRA"},
            "away": {"name": "CB L'Hospitalet", "short": "HOS"},
        },
        "players": {"home": [{"number": 7, "name": "Jugador Prueba"}]},
        "competition": "Liga de prueba",
        "venue": "Pabellón de prueba",
        "date": "2026-12-25",
    }
    stages = []
    dataset = process_match(clip, tmp / "out", config, progress=lambda st, f, d: stages.append((st, f)))
    return {"truth": truth, "dataset": dataset, "out": tmp / "out", "stages": stages, "config": config, "clip": clip}


def test_detects_every_shot_and_ignores_pass_and_dribble(analysed):
    ds = analysed["dataset"]
    truth = analysed["truth"]
    events = ds["events"]
    assert len(events) == len(truth["shots"]) == 8
    assert ds["meta"]["shots"] == 8
    assert ds["meta"]["made"] == 4 and ds["meta"]["miss"] == 4
    for ev, gt in zip(events, truth["shots"]):
        assert abs(ev["t"] - gt["startSec"]) < 0.3


def test_outcomes_zones_types_and_misses_match_ground_truth(analysed):
    ds = analysed["dataset"]
    truth = analysed["truth"]
    for ev, gt in zip(ds["events"], truth["shots"]):
        assert ev["outcome"] == gt["outcome"], (ev["t"], ev["outcome"], gt["outcome"])
        assert ev["shotType"] == gt["shotType"], (ev["t"], ev["shotType"], gt["shotType"])
        assert ev["zone"] == gt["zone"], (ev["t"], ev["zone"], gt["zone"])
        if gt["outcome"] == "miss":
            assert ev.get("missType") == gt["missType"], (ev["t"], ev.get("missType"), gt["missType"])
        else:
            assert "missType" not in ev
        assert ev["points"] == (3 if gt["shotType"] == "3P" else 2)


def test_court_position_distance_and_parabola_are_accurate(analysed):
    ds = analysed["dataset"]
    truth = analysed["truth"]
    for ev, gt in zip(ds["events"], truth["shots"]):
        gx, gz = gt["release"]
        assert abs(ev["courtX"] - gx) < 0.45, (ev["t"], ev["courtX"], gx)
        assert abs(ev["courtZ"] - gz) < 0.45, (ev["t"], ev["courtZ"], gz)
        assert abs(ev["distanceM"] - gt["distanceM"]) < 0.35, (ev["t"], ev["distanceM"], gt["distanceM"])
        p = ev["parabola"]
        assert abs(p["apexHeightM"] - gt["apex"]) < 0.35, (ev["t"], p["apexHeightM"], gt["apex"])
        assert abs(p["releaseHeightM"] - gt["h0"]) < 0.35
        assert 30 <= p["entryAngleDeg"] <= 75
        assert 30 <= p["releaseAngleDeg"] <= 80
        assert 0.5 <= p["flightTimeS"] <= 2.5
        assert p["arcType"] in ("high", "normal", "flat")
        assert 0.2 <= p["xfg"] <= 0.8
        if ev["outcome"] == "made":
            assert abs(p["targetDistanceM"] - ev["distanceM"]) < 0.05
        else:
            assert ev["distanceM"] - 2.0 <= p["targetDistanceM"] <= ev["distanceM"] + 0.8
        assert 0 <= ev["u"] <= 1 and 0 <= ev["v"] <= 1
        assert ev["confidence"] >= 0.6


def test_match_json_schema_score_and_quarters(analysed):
    ds = analysed["dataset"]
    out = analysed["out"]
    saved = json.loads((out / "match.json").read_text(encoding="utf-8"))
    assert saved == ds
    assert ds["schema"] == "shotcoach.match.v1"
    match = ds["match"]
    assert match["teams"]["home"]["name"] == "CB Prat"
    assert match["teams"]["away"]["short"] == "HOS"
    assert match["competition"] == "Liga de prueba"
    assert match["date"] == "2026-12-25"
    assert match["quarters"] == 4
    assert match["quarterSeconds"] >= 1
    # 4 makes: 3 + 2 + 3 + 2 = 10 points for the attacking team
    assert match["finalScore"] == {"home": 10, "away": 0}
    assert sum(q["home"] for q in match["quarterScores"]) == 10
    assert sum(q["away"] for q in match["quarterScores"]) == 0
    # roster: named player + unassigned placeholder
    roster = match["teams"]["home"]["roster"]
    assert [p["name"] for p in roster] == ["Jugador Prueba", "Sin asignar"]
    assert roster[0]["number"] == 7
    assert all(ev["player"] == "home-unassigned" for ev in ds["events"])
    assert all(ev["team"] == "home" for ev in ds["events"])
    # running score is cumulative and ids are sequential
    score = 0
    for i, ev in enumerate(ds["events"], 1):
        assert ev["id"] == f"s-{i:03d}"
        if ev["outcome"] == "made":
            score += ev["points"]
        assert ev["scoreAfter"] == {"home": score, "away": 0}
        assert ev["flags"]["clutch"] is False
        assert ev["playType"] == "Sin clasificar"
    meta = ds["meta"]
    assert meta["detector"] == "hsv"
    assert meta["video"]["fps"] == 25
    assert meta["video"]["width"] == 960 and meta["video"]["height"] == 540
    assert meta["calibration"]["rim"]["u"] == pytest.approx(analysed["truth"]["rim"]["u"])
    assert len(meta["calibration"]["paint"]) == 4
    assert [s["id"] for s in meta["stages"]] == ["scan", "flights", "shots", "metrics", "write"]


def test_progress_reports_all_stages(analysed):
    stages = analysed["stages"]
    seen = [s for s, _ in stages]
    for stage in ("scan", "flights", "shots", "metrics", "write"):
        assert stage in seen
    assert stages[-1] == ("write", 1.0)
    assert all(0.0 <= f <= 1.0 for _, f in stages)


def test_missing_calibration_is_rejected(tmp_path):
    clip = tmp_path / "clip.mp4"
    clip.write_bytes(b"not a video")
    with pytest.raises(ValueError):
        process_match(clip, tmp_path / "out", {"detector": "hsv"})


def test_zone_classifier_real_court():
    assert zone_for(0.0, 1.0) == "paint_center"
    assert zone_for(2.0, 5.0) == "paint_center"
    assert zone_for(0.0, 6.5) == "mid_center"
    assert zone_for(-3.0, 4.0) == "wing_l_top"
    assert zone_for(-3.0, 6.0) == "wing_l_mid"
    assert zone_for(3.0, 6.0) == "wing_r_mid"
    assert zone_for(0.0, 9.0) == "three_c"
    assert zone_for(-5.0, 8.0) == "three_l"
    assert zone_for(5.0, 8.0) == "three_r"
    assert zone_for(-6.9, 2.0) == "corner_l"
    assert zone_for(6.9, 2.0) == "corner_r"
    assert zone_for(0.0, 5.8, "FT") == "ft"
    assert shot_type_for("corner_l") == "3P"
    assert shot_type_for("paint_center") == "2P"
    assert shot_type_for("ft") == "FT"
    assert xfg_for("FT", "ft", 4.6) == 0.76
    assert 0.2 < xfg_for("3P", "three_c", 7.0) < 0.4
    assert 0.3 < xfg_for("2P", "paint_center", 1.5) < 0.6
    assert math.isclose(xfg_for("3P", "corner_l", 6.9), xfg_for("3P", "corner_r", 6.9))


def test_default_run_is_not_downscaled(analysed):
    meta = analysed["dataset"]["meta"]
    assert meta["downscaled"] is False
    assert meta["workSize"] == {"width": 960, "height": 540}
    assert meta["partial"] is False
    assert meta["progress"] == 100.0


def test_downscale_working_copy_and_metadata(tmp_path):
    clip = tmp_path / "synthetic-match.mp4"
    truth = make_match_clip(clip)
    config = {"rim": truth["rim"], "paint": truth["paint"], "detector": "hsv", "maxScanWidth": 640}
    out = tmp_path / "out"
    dataset = process_match(clip, out, config)
    meta = dataset["meta"]
    assert meta["downscaled"] is True
    assert meta["workSize"] == {"width": 640, "height": 360}
    # meta.video still describes the original recording
    assert meta["video"]["width"] == 960 and meta["video"]["height"] == 540
    cap = cv2.VideoCapture(str(clip))
    orig_frames = int(cap.get(cv2.CAP_PROP_FRAME_COUNT))
    orig_fps = cap.get(cv2.CAP_PROP_FPS)
    cap.release()
    assert meta["video"]["frames"] == orig_frames
    assert meta["video"]["fps"] == pytest.approx(orig_fps)
    assert meta["video"]["durationS"] == pytest.approx(orig_frames / orig_fps, abs=0.01)
    assert meta["calibration"]["rim"]["radiusU"] == pytest.approx(truth["rim"]["radiusU"], abs=1e-4)
    assert len(dataset["events"]) == len(truth["shots"]) == 8
    assert not (out / "work.mp4").exists()


def test_progressive_partials_and_final_matches_one_pass(analysed, tmp_path):
    out = tmp_path / "chunked"
    partials = []
    on_disk = []

    def on_partial(dataset):
        partials.append(dataset)
        on_disk.append(json.loads((out / "match.json").read_text(encoding="utf-8")))

    config = dict(analysed["config"], chunkSeconds=4)
    dataset = process_match(analysed["clip"], out, config, on_partial=on_partial)

    assert len(partials) >= 2
    assert all(p["meta"]["partial"] is True for p in partials)
    assert all(p["match"]["status"] == "live" for p in partials)
    # the partial is already on disk when the hook fires
    assert [p["meta"]["shots"] for p in on_disk] == [p["meta"]["shots"] for p in partials]
    assert all(p["meta"]["partial"] is True for p in on_disk)

    progresses = [p["meta"]["progress"] for p in partials]
    assert progresses == sorted(progresses)
    assert 0.0 < progresses[0] < progresses[-1] <= 100.0
    # partials are written while the video is still being scanned (scan = 0-60%)
    during_scan = [p for p in partials if p["meta"]["partial"] is True and p["meta"]["progress"] < 60]
    assert len(during_scan) >= 2
    assert partials[0]["meta"]["progress"] < 60
    assert partials[0]["meta"]["shots"] >= 1
    shots = [p["meta"]["shots"] for p in partials]
    assert shots == sorted(shots)
    assert shots[-1] == 8

    for p in partials:
        made = {"home": 0, "away": 0}
        for ev in p["events"]:
            if ev["outcome"] == "made":
                made[ev["team"]] += ev["points"]
        assert p["meta"]["shots"] == len(p["events"])
        assert p["match"]["finalScore"] == made
        assert sum(q["home"] for q in p["match"]["quarterScores"]) == made["home"]
        assert sum(q["away"] for q in p["match"]["quarterScores"]) == made["away"]
        assert p["match"]["quarterSeconds"] == analysed["dataset"]["match"]["quarterSeconds"]

    # the final dataset is identical to the one-pass run
    assert dataset == analysed["dataset"]
    saved = json.loads((out / "match.json").read_text(encoding="utf-8"))
    assert saved == dataset
    assert saved["meta"]["partial"] is False
    assert saved["meta"]["progress"] == 100.0
    assert [e["id"] for e in saved["events"]] == [f"s-{i:03d}" for i in range(1, 9)]
