#!/bin/sh
# No hardware access, app switch, network, or firmware operations.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
if [ "$(uname -s)" = Darwin ]; then
    python3 tests/test_desktop_signing.py
    python3 scripts/build_desktop.py --assets-only
    clang -fobjc-arc -Wall -Werror -framework Foundation tests/AudioSetupTest.m -o .build/host-audio
    .build/host-audio
    xcrun swiftc -swift-version 5 -target "$(uname -m)-apple-macosx14.0" platform/macos/DesktopChannel.swift \
        tests/DesktopChannelTest.swift -o .build/host-desktop-channel
    .build/host-desktop-channel
    xcrun swiftc -swift-version 5 -target "$(uname -m)-apple-macosx14.0" platform/macos/MainWindow.swift \
        tests/MainWindowTest.swift -o .build/host-main-window
    .build/host-main-window
    clang -fobjc-arc -Wall -Werror -framework Foundation -framework CoreAudio -framework AudioToolbox \
        tests/VoiceOutputTest.m -o .build/host-output
    .build/host-output
    cargo test --offline --locked --workspace -j 4
    cargo clippy --offline --locked --workspace --all-targets -j 4 -- -D warnings
else
    cargo test --offline --locked -p fovea-adv-core -p fovea-adv-recovery
    cargo clippy --offline --locked -p fovea-adv-core -p fovea-adv-recovery --all-targets -- -D warnings
fi
python3 scripts/desktop_recovery.py --test
# Only the integration checkout owns both sides of the wire protocol.
if [ "$(uname -s)" = Darwin ] && [ -f firmware/DotADV/Desk.hpp ]; then
    ssl="${FOVEA_TEST_SSL:-/opt/homebrew/opt/openssl@3}"
    if [ -f "$ssl/include/openssl/evp.h" ]; then
        clang++ -std=c++17 -Wall -Wextra -Werror -Ifirmware/DotADV -I"$ssl/include" tests/drive_peer.cpp \
            -L"$ssl/lib" -lcrypto -o .build/host-drive-peer
        FOVEA_DRIVE_PEER="$PWD/.build/host-drive-peer" cargo test --offline --locked -p fovea-adv-desktop cpp_drive_roundtrip -- --ignored
    fi
    for name in core match mirror; do
        clang++ -std=c++17 -Wall -Wextra -Werror -Ifirmware/DotADV "tests/$name.cpp" -o ".build/host-$name"
    done
    clang++ -std=c++17 -Wall -Wextra -Werror -Ifirmware/DotADV core/tests/config_peer.cpp -o .build/host-config
    clang++ -std=c++17 -Wall -Wextra -Werror -Ifirmware/DotADV tests/upgrade.cpp -o .build/host-upgrade
    cargo test --offline --locked -p fovea-adv-core --features firmware-tests --lib cpp_apply_large_image_then_observe_reboot
    cargo test --offline --locked -p fovea-adv-core --features firmware-tests --test firmware
    fixture="$PWD/outputs/firmware/0.4.10-2026121803/Fovea-ADV-0.4.10.fadv"
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/firmware/0.4.10-2026121802/Fovea-ADV-0.4.10.fadv"
    fi
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/firmware/0.4.9-2026121801/Fovea-ADV-0.4.9.fadv"
    fi
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/firmware/0.4.8-2026121704/Fovea-ADV-0.4.8.fadv"
    fi
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/firmware/0.4.7-2026121703/Fovea-ADV-0.4.7.fadv"
    fi
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/firmware/0.4.6-2026121702/Fovea-ADV-0.4.6.fadv"
    fi
    if [ ! -f "$fixture" ]; then
        fixture="$PWD/outputs/fovea-adv-firmware/firmware-v0.4.4-2026121607/Fovea-ADV-0.4.4.fadv"
    fi
    if [ -f "$fixture" ]; then
        # Compile the current receiver against the source device's build number.
        # Flash, button, clock and on-board signature checks are simulated.
        # The Rust service verifies the actual signed package.
        peer="$PWD/.build/receiver-043"
        mkdir -p "$peer"
        cp firmware/DotADV/Upgrade.hpp "$peer/"
        printf '%s\n' '#pragma once' 'namespace dot { constexpr uint32_t firmwareBuild=2026121606; }' > "$peer/Version.hpp"
        clang++ -std=c++17 -Wall -Wextra -Werror -I"$peer" -Ifirmware/DotADV tests/upgrade.cpp -o "$peer/host"
        FOVEA_SIGNED_FIXTURE="$fixture" FOVEA_TEST_PEER="$peer/host" \
            cargo test --offline --locked -p fovea-adv-service signed_usb_update -- --ignored --nocapture
    fi
fi
