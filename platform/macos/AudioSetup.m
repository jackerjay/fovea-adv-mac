// The window has no audio stream, device removal or default-device API.
// Return the same rate or setup error as the service's playback check.
#import "../../mac/ADVAudioDevices.h"

int fovea_audio_inspect(void) {
    AudioDeviceID source;
    return inspectADVOutput(&source);
}

// Only reached after a native confirmation. Check identity again here since
// hardware can change while the dialog is visible.
int fovea_audio_create(void) {
    @autoreleasepool {
        AudioDeviceID source, channel;
        int before = inspectADVOutput(&source);
        if (before != -3) return before;
        OSStatus result = AudioHardwareCreateAggregateDevice(
            (__bridge CFDictionaryRef)advChannelConfiguration(), &channel);
        // The aggregate can take time to appear. Never retry creation.
        int after = fovea_audio_inspect();
        for (int i=0; result==noErr && i<12 && (after==-3 || after==-1); ++i) {
            usleep(100000);
            after = fovea_audio_inspect();
        }
        return after;
    }
}
