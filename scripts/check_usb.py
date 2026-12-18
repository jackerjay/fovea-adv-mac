"""Read only the running Mac service. Never open a serial port or start a bridge."""
import argparse
import asyncio
import json
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"mac"))
from adv_service import attach


async def snapshot():
    reader, writer = await attach()
    try:
        message = json.loads(await reader.readline())
        desk = message.get("desk", {})
        if message.get("phase") != "online" or not message.get("verified"):
            raise RuntimeError("ADV connection lost")
        return (message["generation"], message.get("firmwareBuild"), bool(desk.get("wired")),
                desk.get("keyboard"), bool(message.get("voiceReady")), desk.get("usbHealth", {}))
    finally:
        writer.close()
        await writer.wait_closed()


async def monitor(seconds):
    start = time.monotonic()
    samples = []
    initial = previous = None
    fallbacks = outages = 0
    while True:
        t = time.monotonic()
        state = await asyncio.wait_for(snapshot(), 4)
        samples.append((time.monotonic()-t)*1000)
        if initial is None:
            initial = state
            if not state[2] or state[3] != "USB":
                raise RuntimeError("Start with USB active and the ADV keyboard routed over USB")
        if initial[:2] != state[:2]:
            raise RuntimeError("Session or firmware changed during measurement")
        if previous:
            outages += int(previous[2] and not state[2])
            fallbacks += int(previous[3] == "USB" and state[3] != "USB")
        previous = state
        if time.monotonic()-start >= seconds:
            break
        await asyncio.sleep(.205)
    report = dict(seconds=round(time.monotonic()-start, 1), firmwareBuild=state[1],
                  samples=len(samples), maxResponseMs=round(max(samples), 2),
                  slowResponses=sum(t >= 120 for t in samples), wiredOutages=outages,
                  keyboardFallbacks=fallbacks, voiceReady=state[4])
    health = state[-1]
    if health:
        for counter in ("drops", "lateReads"):
            report[counter] = health[counter]-initial[-1][counter]
        if report["drops"]:
            report["lastReason"] = health["reason"]
    print(json.dumps(report, indent=2))
    return not (outages or fallbacks or report.get("drops") or initial[4] != state[4])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=int, default=120)
    args = parser.parse_args()
    if args.seconds < 1:
        parser.error("--seconds must be positive")
    try:
        raise SystemExit(0 if asyncio.run(monitor(args.seconds)) else 1)
    except (OSError, RuntimeError, ValueError) as error:
        raise SystemExit(f"USB check incomplete: {error}") from None
