// Private AUHAL output. No device creation, input tap or default device change.
#import "../../mac/ADVAudioDevices.h"
#import <CoreAudio/HostTime.h>
#import <AudioToolbox/AudioToolbox.h>

typedef void (*Render)(void *, float *, uint32_t, uint64_t, uint64_t);
typedef struct {
    AudioUnit unit;
    AudioDeviceID device;
    UInt32 rate;
    Render render;
    void *player;
} Output;

static uint64_t adv_host_ns(void) { return AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()); }
uint64_t adv_clock_ms(void) { return clock_gettime_nsec_np(CLOCK_MONOTONIC) / 1000000; }

int adv_audio_rate(void) {
    AudioDeviceID device;
    return inspectADVOutput(&device);
}
static OSStatus render(void *ctx, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *time,
                       UInt32 bus, UInt32 frames, AudioBufferList *data) {
    Output *out = ctx;
    if (!data || data->mNumberBuffers != 1 || data->mBuffers[0].mNumberChannels != 2 ||
        frames > 65536 || data->mBuffers[0].mDataByteSize < frames * 8 ||
        !data->mBuffers[0].mData) return kAudio_ParamError;
    uint64_t now = adv_host_ns();
    if (!time || !(time->mFlags & kAudioTimeStampHostTimeValid)) {
        memset(data->mBuffers[0].mData, 0, frames * 8);
        return noErr;
    }
    // HAL supplies presentation time in the host clock domain.
    uint64_t when = AudioConvertHostTimeToNanos(time->mHostTime);
    out->render(out->player, data->mBuffers[0].mData, frames * 2, now, when);
    return noErr;
}

static BOOL bound(Output *out) {
    AudioDeviceID selected = 0;
    UInt32 size = sizeof(selected);
    return !AudioUnitGetProperty(out->unit, kAudioOutputUnitProperty_CurrentDevice,
                                 kAudioUnitScope_Global, 0, &selected, &size) && selected == out->device;
}

void adv_audio_close(Output *out) {
    if (out->unit) {
        AudioOutputUnitStop(out->unit);
        AudioUnitUninitialize(out->unit);
        AudioComponentInstanceDispose(out->unit);
    }
    free(out);
}

int adv_audio_healthy(Output *out) {
    AudioDeviceID device;
    return bound(out)
        && inspectADVOutput(&device) == (int)out->rate && device == out->device;
}

Output *adv_audio_start(int rate, void *player, Render cb) {
    AudioDeviceID device;
    if (rate <= 0 || inspectADVOutput(&device) != rate) return NULL;
    AudioComponentDescription desc = {kAudioUnitType_Output, kAudioUnitSubType_HALOutput, kAudioUnitManufacturer_Apple, 0, 0};
    AudioComponent component = AudioComponentFindNext(NULL, &desc);
    if (!component) return NULL;
    Output *out = calloc(1, sizeof(Output));
    if (!out) return NULL;
    out->device = device;
    out->render = cb;
    out->player = player;
    out->rate = rate;
    AudioStreamBasicDescription format = {
        .mSampleRate=rate, .mFormatID=kAudioFormatLinearPCM, .mFormatFlags=kAudioFormatFlagsNativeFloatPacked,
        .mBytesPerPacket=8, .mFramesPerPacket=1, .mBytesPerFrame=8, .mChannelsPerFrame=2, .mBitsPerChannel=32
    };
    AURenderCallbackStruct callback = {render, out};
    if (AudioComponentInstanceNew(component, &out->unit) ||
        AudioUnitSetProperty(out->unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &device, sizeof(device)) ||
        AudioUnitSetProperty(out->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &format, sizeof(format)) ||
        AudioUnitSetProperty(out->unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &callback, sizeof(callback)) ||
        AudioUnitInitialize(out->unit) || !bound(out) || AudioOutputUnitStart(out->unit)) {
        adv_audio_close(out);
        return NULL;
    }
    return out;
}
