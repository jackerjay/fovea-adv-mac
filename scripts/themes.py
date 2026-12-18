"""Resolve the same ordered LCD colors for browser previews and the ESP32."""
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "themes/companions.json"
HEADER = ROOT / "firmware/DotADV/Theme.hpp"
STATES = ("idle", "run", "wait", "stop", "done", "fail")


def resolve():
    data = json.loads(SOURCE.read_text())
    pets = sorted(data["companions"], key=lambda pet: pet["id"])
    if [pet["id"] for pet in pets] != list(range(13)):
        raise ValueError("Companion IDs 0 to 12 must each occur once")
    for pet in pets:
        mode = data["modes"][pet["mode"]]
        pet.update(mode)
        pet.setdefault("emphasis", pet["accent"])
    return dict(bar=data["bar"], selectedInk=data["selectedInk"], pets=pets)


def header(theme):
    def rgb(value):
        if not re.fullmatch(r"#[0-9a-fA-F]{6}", value):
            raise ValueError(f"Invalid LCD color {value!r}")
        return "0x" + value[1:]

    lines = ["// Generated from themes/companions.json by scripts/tiles.py.",
             "#pragma once", "namespace dot {",
             "struct CompanionTheme { int bg,accent,ink,muted,emphasis,key; bool light; int states[6]; };",
             "struct BarTheme { int bg,ink,muted,error; };",
             "constexpr BarTheme panelBar={" + ",".join(rgb(theme["bar"][k]) for k in ("bg","ink","muted","error")) + "};",
             "constexpr int selectedInk=" + rgb(theme["selectedInk"]) + ";",
             "constexpr CompanionTheme companionThemes[]={"]
    for pet in theme["pets"]:
        colors = [rgb(pet[k]) for k in ("bg","accent","ink","muted","emphasis","key")]
        states = [rgb(pet["states"][k]) for k in STATES]
        light = "true" if pet["mode"] == "light" else "false"
        lines.append("  {" + ",".join(colors) + "," + light + ",{" + ",".join(states) + "}},")
    return "\n".join([*lines, "};", "}", ""])
