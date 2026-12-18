#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p .build
if [ -d firmware/DotADV ]; then
  sh scripts/check_firmware.sh
fi
PYTHONPATH=mac python3 -m unittest discover -s tests -p 'test_*.py' -v
[ -d mac/app ] || exit 0
if [ "$(uname -s)" = Darwin ]; then
  python3 tests/https_channel.py
  python3 - <<'PY'
from scripts.build_mac import ROOT, build_ui
from tempfile import TemporaryDirectory
import subprocess
with TemporaryDirectory(dir=ROOT/".build") as temp:
    ui = ROOT / temp / "ui"
    build_ui(ui)
    subprocess.run(["xcrun", "swiftc", "-swift-version", "5", "-parse-as-library",
                    "mac/app/TrayState.swift", "mac/app/MenuBar.swift", "tests/MenuBarTest.swift",
                    "-o", ui.parent/"menu-test"], check=True)
    subprocess.run([ui.parent/"menu-test", ui], check=True)
PY
fi
if [ -d outputs/firmware ]; then
  PYTHONPATH=mac python3 -c 'import adv_firmware, pathlib; pathlib.Path(".build/test-release.der").write_bytes(adv_firmware.RELEASE_KEY)'
  xcrun swiftc -parse-as-library mac/app/UpdatePackage.swift tests/UpdatePackageTest.swift -o .build/package-test
  for package in outputs/firmware/*/Fovea-ADV-*.fadv; do
    [ -f "$package" ] || continue
    release=$(basename "$(dirname "$package")")
    .build/package-test "$package" .build/test-release.der "${release%-*}" "${release##*-}"
  done
fi
