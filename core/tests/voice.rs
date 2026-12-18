use fovea_adv_core::audio::{
    Playback, Player,
    Route::{Ble, Usb},
};

fn packet(kind: u8, seq: u16) -> Vec<u8> {
    let mut raw = vec![1, kind, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    raw[6..8].copy_from_slice(&seq.to_le_bytes());
    if matches!(kind, 1 | 2) {
        raw[8..10].copy_from_slice(&320u16.to_le_bytes())
    }
    if kind == 2 {
        raw.extend_from_slice(&[0x10, 0x20, 3, 0]);
        raw.extend_from_slice(&[0; 160]);
    }
    raw
}

#[test]
fn reversed_end_and_dac_fence() {
    for rate in [16000, 24000, 32000, 44100, 48000, 88200, 96000] {
        let mut p = Player::new(rate).unwrap();
        p.receive(Usb, &packet(1, 0), 0);
        p.receive(Usb, &packet(2, 0), 20);
        p.receive(Usb, &packet(3, 1), 40);
        assert_eq!(p.stage(), "draining");
        p.receive(Ble, &packet(2, 1), 41);
        p.receive(Ble, &packet(4, 0), 41);
        assert_eq!(p.active(), Some(Usb));
        assert!(p.poll(42, 0).is_none());
        p.receive(Usb, &packet(2, 1), 43);
        p.receive(Usb, &packet(2, 1), 44);
        assert!(p.poll(44, 0).is_none());
        let mut pcm = vec![0.; (rate / 25 * 2) as usize];
        p.render(&mut pcm, 50_000_000);
        assert!(pcm
            .as_chunks::<2>()
            .0
            .iter()
            .all(|s| s[0] == s[1] && s[0] > 0.));
        assert!(p.poll(89, 89_999_999).is_none());
        let ack = p.poll(90, 90_000_000).unwrap();
        assert_eq!(ack.route, Usb);
        assert_eq!(ack.bytes, [1, 7, 5, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
        assert_eq!(p.stats.completed, 0);
        p.acknowledged(&ack, true);
        assert!(p.poll(100, 100_000_000).is_none());
        assert_eq!(p.stats.completed, 1);
        assert_eq!(p.stats.lost, 0);
    }
}

#[test]
fn loss_backpressure_and_timeout() {
    let mut p = Player::new(48000).unwrap();
    p.receive(Ble, &packet(1, 0), 0);
    for seq in [0, 2, 3, 4] {
        p.receive(Ble, &packet(2, seq), seq.into());
    }
    p.receive(Ble, &packet(3, 5), 5);
    assert!(p.poll(49, 0).is_none());
    assert_eq!(p.stats.lost, 1);
    assert!(p.poll(50, 0).is_none());
    assert_eq!(p.stats.lost, 2);
    let mut pcm = vec![0.; 960 * 2 * 6];
    p.render(&mut pcm, 0);
    assert!(pcm[1924..3840].iter().all(|x| *x == 0.));
    assert_eq!(p.poll(120, 120_000_000).unwrap().bytes[1], 7);
    p.receive(Ble, &packet(1, 0), 200);
    for i in 0..100 {
        p.receive(Ble, &packet(2, i), 201);
    }
    assert_eq!(p.stats.discarded, 70);
    let reply = p.poll(1400, 0).unwrap();
    assert_eq!(reply.bytes[1], 9);
    p.acknowledged(&reply, false);
    assert_eq!(p.stats.failed, 1);
}

#[test]
fn disconnect_clears_audio_and_rejects_malformed() {
    let mut p = Player::new(16000).unwrap();
    p.receive(Usb, &packet(1, 0), 0);
    for seq in 0..4 {
        p.receive(Usb, &packet(2, seq), 20);
    }
    p.disconnect(Usb);
    let mut out = [1.; 1600];
    p.render(&mut out, 20_000_000);
    assert!(out.iter().all(|x| *x == 0.));
    assert_eq!(p.stats.aborted, 1);
    p.receive(Ble, &packet(1, 0), 21);
    assert!(p.receive(Usb, &packet(3, 4), 22).is_none());
    let mut bad = packet(2, 0);
    bad[14] = 89;
    for raw in [
        bad,
        packet(2, 14),
        vec![1, 2, 5, 0, 0, 0, 0, 0, 255, 255, 0, 0],
    ] {
        p.receive(Ble, &packet(1, 0), 25);
        assert_eq!(p.receive(Ble, &raw, 26).unwrap().bytes[1], 9);
    }
}

fn draining(rate: u32) -> Playback {
    let stream = Playback::new(rate).unwrap();
    assert_eq!(stream.progress(|| 0), None);
    stream.render(&mut [0.; 32], 1, 1_000_000, 1_500_000);
    let mut player = stream.player.lock().unwrap();
    player.recording(Some((1, 1)));
    for kind in [1, 2, 3] {
        assert!(player.receive(Usb, &packet(kind, 0), 10).is_none());
    }
    assert!(player.poll(10, 1_000_000).is_none());
    drop(player);
    stream
}

#[test]
fn playback_resume_silences_stale_queue_even_before_owner_wakes() {
    for (elapsed, host) in [
        (501, 501_000_000),
        (5001, 1_999_999),
        (0, 2_000_000),
        (2, 999_999),
    ] {
        let stream = draining(16000);
        for delta in [0, 1, 2] {
            let mut dst = [1.; 640];
            stream.render(&mut dst, elapsed + delta, host + delta, host + delta);
            assert_eq!(dst, [0.; 640]);
            assert_eq!(stream.progress(|| elapsed + delta), None);
        }
        let mut player = stream.player.lock().unwrap();
        assert_eq!(player.stats.completed, 0);
        player.disconnect(Usb);
        assert_eq!(player.stats.aborted, 1);
        assert!(player.take_utterance().is_none());
    }
}

#[test]
fn playback_only_callback_time_can_confirm_the_final_sample() {
    for rate in [16000, 24000, 32000, 44100, 48000, 88200, 96000] {
        let stream = draining(rate);
        let mut stereo = vec![0.; (rate / 25) as usize];
        // At 11 ms HAL requests samples starting at 20 ms. Last sample ends at 40 ms.
        stream.render(&mut stereo, 11, 11_000_000, 20_000_000);
        assert!(stereo.iter().all(|x| *x > 0.));
        let poll = |now| {
            stream
                .player
                .lock()
                .unwrap()
                .poll(now, stream.progress(|| now).unwrap())
        };
        assert!(poll(50).is_none());
        stream.render(&mut stereo, 51, 39_999_999, 65_000_000);
        assert!(poll(51).is_none());
        stream.render(&mut stereo, 52, 40_000_000, 66_000_000);
        let reply = poll(52).unwrap();
        assert_eq!(&reply.bytes[..3], &[1, 7, 5]);
        let mut player = stream.player.lock().unwrap();
        assert!(player.take_utterance().is_none());
        player.acknowledged(&reply, true);
        assert_eq!(player.take_utterance().unwrap().pcm.len(), 640);
        assert!(player.take_utterance().is_none());
        assert_eq!(player.stats.completed, 1);
    }
}

#[test]
fn playback_lock_contention_outputs_silence_without_consuming_samples() {
    let stream = draining(16000);
    let mut samples = [1.; 640];
    let lock = stream.player.lock().unwrap();
    stream.render(&mut samples, 10, 10_000_000, 11_000_000);
    assert_eq!(samples, [0.; 640]);
    drop(lock);
    assert_eq!(stream.progress(|| 509), Some(10_000_000));
    stream.render(&mut samples, 509, 509_000_000, 508_000_000);
    assert!(samples.iter().all(|s| *s > 0.));
    assert_eq!(stream.progress(|| 1009), None);
}
