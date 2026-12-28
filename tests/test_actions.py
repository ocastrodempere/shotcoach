"""Action detection heuristics on synthetic ball and player tracks."""

from __future__ import annotations

import math

from shotcoach.actions import detect_actions

FPS = 25.0
STRIDE = 1


class _FlatCam:
    """Identity camera: reference pixels are already court metres."""

    def court_at(self, px, py, height):
        return (px, py)


def _build_scenario():
    """Ball + players in court coordinates (x across, z from baseline to half-court)."""
    ball = []
    persons = []
    n = int(7.5 * FPS)
    for f in range(n):
        t = f / FPS
        obs = []
        if t < 2.0:
            # home A brings the ball up; home B sets a screen at (0.8, 7.0)
            ax, az = 0.0, 9.0 - 2.0 * t
            obs.append({"x": ax, "z": az, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.2, "z": 5.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, ax, az))
        elif t < 2.6:
            # missed shot at t=2.0: the ball flies to the rim and comes down
            u = (t - 2.0) / 0.6
            bx = 0.0 if u < 0.5 else (u - 0.5) * 2.0
            bz = 5.0 - 3.4 * math.sin(math.pi * u) if u < 0.5 else 1.6 + (u - 0.5) * 4.8
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 1.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, bx, bz))
        elif t < 3.0:
            # away C grabs the rebound at (1.0, 4.0)
            cx, cz = 1.0, 4.0
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": cx, "z": cz, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, cx, cz))
        elif t < 4.0:
            # away C holds the ball
            cx, cz = 1.0, 4.0
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": cx, "z": cz, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, cx, cz))
        elif t < 4.6:
            # ball out on the sideline
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 7.0, "z": 6.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, 8.2, 6.0))
        elif t < 5.6:
            # away D inbounds and holds the ball
            dx, dz = 2.0, 5.0
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 7.0, "z": 6.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": dx, "z": dz, "hue": 110.0, "conf": 0.9})
            ball.append((f, dx, dz))
        elif t < 6.1:
            # ball out on the baseline
            obs.append({"x": 0.0, "z": 5.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 2.0, "z": 5.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, 0.0, -0.6))
        else:
            # home A gets the ball back
            ax, az = 0.0, 6.0
            obs.append({"x": ax, "z": az, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 0.8, "z": 7.0, "hue": 10.0, "conf": 0.9})
            obs.append({"x": 2.0, "z": 5.0, "hue": 110.0, "conf": 0.9})
            obs.append({"x": -3.0, "z": 4.0, "hue": 110.0, "conf": 0.9})
            ball.append((f, ax, az))
        persons.append((f, obs))
    shots = [
        {
            "type": "shot",
            "team": "home",
            "outcome": "miss",
            "releaseFrame": int(2.0 * FPS),
            "endFrame": int(2.3 * FPS),
            "courtX": 0.0,
            "courtZ": 5.0,
            "t": 2.0,
        }
    ]
    return ball, persons, shots


def _run():
    ball, persons, shots = _build_scenario()
    return detect_actions(
        ball_track=ball,
        person_obs=persons,
        cam=_FlatCam(),
        shots=shots,
        fps=FPS,
        stride=STRIDE,
        q_seconds=600.0,
        quarters=4,
        attacking="home",
        switch_half=False,
        duration=600.0,
    )


def test_detects_attack_and_pick_and_roll():
    actions = _run()
    kinds = [a["kind"] for a in actions]
    assert "ataque" in kinds
    assert "bloqueo_directo" in kinds
    atk = [a for a in actions if a["kind"] == "ataque"]
    assert atk and all(a["type"] == "action" for a in atk)
    assert any(a["team"] == "home" for a in atk)
    assert any(a["team"] == "away" for a in atk)
    blk = [a for a in actions if a["kind"] == "bloqueo_directo"][0]
    assert blk["team"] == "home"
    assert 0.3 <= blk["t"] <= 1.6


def test_detects_sideline_and_baseline_inbounds():
    actions = _run()
    bandas = [a for a in actions if a["kind"] == "banda"]
    fondos = [a for a in actions if a["kind"] == "fondo"]
    assert bandas, "saque de banda no detectado"
    assert fondos, "saque de fondo no detectado"
    assert 4.0 <= bandas[0]["t"] <= 4.7
    assert 5.5 <= fondos[0]["t"] <= 6.2
    assert bandas[0]["detail"] == "Saque de banda"
    assert fondos[0]["detail"] == "Saque de fondo"


def test_detects_rebound_after_miss():
    actions = _run()
    reb = [a for a in actions if a["kind"] == "rebote"]
    assert reb, "rebote no detectado"
    assert reb[0]["team"] == "away"
    assert "defensivo" in reb[0]["detail"]
    assert 2.2 <= reb[0]["t"] <= 3.2


def test_events_are_sorted_and_well_formed():
    actions = _run()
    assert actions == sorted(actions, key=lambda e: (e["t"], e["kind"]))
    for a in actions:
        assert a["type"] == "action"
        assert a["team"] in ("home", "away")
        assert a["player"] == f"{a['team']}-unassigned"
        assert 0.0 <= a["confidence"] <= 1.0
        assert a["tEnd"] >= a["t"]
        assert a["q"] >= 1
        assert "scoreAfter" in a


def test_no_actions_without_ball():
    assert (
        detect_actions(
            ball_track=[],
            person_obs=[],
            cam=_FlatCam(),
            shots=[],
            fps=FPS,
            stride=STRIDE,
            q_seconds=600.0,
            quarters=4,
            attacking="home",
            switch_half=False,
            duration=600.0,
        )
        == []
    )
