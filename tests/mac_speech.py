"""Opt-in synthetic fixture for the packaged transcriber. No microphone or live history."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import wave


def main(helper):
    installed = json.loads(subprocess.check_output([helper, "--list"], timeout=15))
    if 'zh_CN' in installed:
        locale, voice, line, keyword = 'zh_CN', 'Tingting', '今天天气很好，我们一起去公园散步。', '公园'
    elif 'en_US' in installed:
        locale, voice, line, keyword = 'en_US', 'Samantha', 'It is a wonderful day for a walk in the park.', 'park'
    else:
        raise SystemExit('Requires an installed zh_CN or en_US model and voice')
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / 'synthetic.wav'
        subprocess.run(["/usr/bin/say", "-v", voice, "-o", path, "--file-format=WAVE",
                        "--data-format=LEI16@16000", line], check=True, timeout=20)
        with wave.open(str(path), 'rb') as reader:
            assert (reader.getnchannels(), reader.getframerate(), reader.getsampwidth()) == (1, 16000, 2)
            pcm = reader.readframes(reader.getnframes())
    text = subprocess.check_output([helper, locale], input=pcm, timeout=60).decode()
    assert keyword in text.lower(), text
    print(f"PASS FoveaSpeech synthetic {locale}, {len(pcm)//32} ms, {len(text)} characters, keyword matched")
    for arg, data in [("invalid", pcm), (locale, b"\x01"), (locale, b"")]:
        result = subprocess.run([helper, arg], input=data, capture_output=True, timeout=20)
        assert result.returncode and not result.stdout
    print("PASS invalid locale, incomplete sample and empty input rejected")
    if "--chain" in sys.argv:
        root = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as tmp:
            encoder = Path(tmp) / "codec"
            subprocess.run(["clang++", "-std=c++17", "-Wall", "-Werror", "-Ifirmware/DotADV",
                            "core/tests/speech_encoder.cpp", "-o", encoder], cwd=root, check=True)
            frames = subprocess.check_output([encoder],input=pcm)
            assert len(frames)%176 == 0
            packets = Path(tmp) / "synthetic.adpcm"
            packets.write_bytes(frames)
            subprocess.run(["cargo","test","--offline","--locked","-p","fovea-adv-service",
                            "synthetic_usb_speech","--","--ignored","--nocapture"], cwd=root, check=True,
                           env=dict(os.environ, ADV_FIXTURE_FRAMES=str(packets), ADV_FIXTURE_HELPER=str(helper),
                                    ADV_FIXTURE_LOCALE=locale, ADV_FIXTURE_KEYWORD=keyword))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
