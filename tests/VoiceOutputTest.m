// Run the production callback on stack buffers. No device or AudioUnit is opened.
#import "../platform/macos/VoiceOutput.m"
#include <assert.h>

static unsigned calls;
static uint64_t earliest, expected;
static void capture(void *ctx, float *data, uint32_t samples, uint64_t host, uint64_t first) {
    assert(ctx == &calls && samples == 8);
    assert(host >= earliest && host <= adv_host_ns() && first == expected);
    ++calls;
    for (unsigned i = 0; i < samples; ++i) data[i] = (float)(i + 1);
}

int main(void) {
    Output output = {.render = capture, .player = &calls};
    float samples[9] = {0};
    samples[8] = 42;
    AudioBufferList list = {.mNumberBuffers = 1, .mBuffers = {{2, 32, samples}}};
    AudioTimeStamp stamp = {.mFlags = kAudioTimeStampHostTimeValid};
    earliest = adv_host_ns();
    stamp.mHostTime = AudioGetCurrentHostTime() + AudioConvertNanosToHostTime(20000000);
    expected = AudioConvertHostTimeToNanos(stamp.mHostTime);
    assert(render(&output, NULL, &stamp, 0, 4, &list) == noErr && calls == 1);
    for (int i = 0; i < 8; ++i) assert(samples[i] == i + 1);
    stamp.mFlags = 0;
    assert(render(&output, NULL, &stamp, 0, 4, &list) == noErr && calls == 1);
    for (int i = 0; i < 8; ++i) assert(samples[i] == 0);
    stamp.mFlags = kAudioTimeStampHostTimeValid;
    assert(render(&output, NULL, &stamp, 0, 5, &list) == kAudio_ParamError);
    list.mBuffers[0].mNumberChannels = 1;
    assert(render(&output, NULL, &stamp, 0, 4, &list) == kAudio_ParamError);
    assert(samples[8] == 42 && calls == 1);
    puts("PASS HAL callback: separate host and presentation time, stereo length, silence on invalid time, reject truncated or mono buffers");
}
