#pragma once
#import <Foundation/Foundation.h>
#import <CoreAudio/CoreAudio.h>
#include <unistd.h>

static NSString *const channelName = @"ADV 2ch";
static NSString *const channelUID = @"org.dot.cardputer.adv.loopback.aggregate.v1";
static NSString *const sourceName = @"BlackHole 2ch";
static NSString *const sourceUID = @"BlackHole2ch_UID";

static AudioObjectPropertyAddress address(AudioObjectPropertySelector key) {
    return (AudioObjectPropertyAddress){key, kAudioObjectPropertyScopeGlobal,
                                       kAudioObjectPropertyElementMain};
}

static id readProperty(AudioObjectID device, AudioObjectPropertySelector key) {
    AudioObjectPropertyAddress prop = address(key);
    CFTypeRef value = NULL;
    UInt32 size = sizeof(value);
    if (AudioObjectGetPropertyData(device, &prop, 0, NULL, &size, &value)) return nil;
    return CFBridgingRelease(value);
}

static NSArray<NSNumber *> *devices(void) {
    AudioObjectPropertyAddress prop = address(kAudioHardwarePropertyDevices);
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &prop, 0, NULL, &size))
        return nil;
    NSMutableData *buf = [NSMutableData dataWithLength:size];
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &prop, 0, NULL, &size,
                                   buf.mutableBytes)) return nil;
    const AudioObjectID *ids = buf.bytes;
    NSMutableArray *result = [NSMutableArray array];
    for (unsigned i = 0; i < size / sizeof(*ids); ++i) [result addObject:@(ids[i])];
    return result;
}

// Read-only identity check shared by the installer and the audio output.
static int findADVDevices(AudioDeviceID *source, AudioDeviceID *aggregate) {
    NSArray *list = devices();
    if (!list) return -1;
    AudioDeviceID channel = kAudioObjectUnknown;
    unsigned found = 0;
    *source = kAudioObjectUnknown;
    for (NSNumber *item in list) {
        AudioDeviceID device = item.unsignedIntValue;
        NSString *name = readProperty(device, kAudioObjectPropertyName);
        NSString *uid = readProperty(device, kAudioDevicePropertyDeviceUID);
        if (!name.length || !uid.length) return -1;
        if ([name isEqual:sourceName] || [uid isEqual:sourceUID]) {
            if (![name isEqual:sourceName] || ![uid isEqual:sourceUID] || ++found != 1)
                return -2;
            *source = device;
        }
        if ([name isEqual:channelName] || [uid isEqual:channelUID]) {
            if (channel || ![uid isEqual:channelUID] || ![name isEqual:channelName])
                return -3;
            channel = device;
        }
    }
    if (channel) {
        NSDictionary *config = readProperty(channel, kAudioAggregateDevicePropertyComposition);
        NSArray *members = config[@kAudioAggregateDeviceSubDeviceListKey];
        if (members.count != 1 || ![members[0][@kAudioSubDeviceUIDKey] isEqual:sourceUID] ||
            [config[@kAudioAggregateDeviceTapListKey] count] != 0)
            return -4;
    }

    *aggregate = channel;
    return 0;
}

static inline int inspectADVOutput(AudioDeviceID *source) {
    @autoreleasepool {
        AudioDeviceID channel;
        int code = findADVDevices(source, &channel);
        if (code) return code == -1 ? -1 : -4;
        if (!*source) return -2;
        Float64 rate = 0;
        UInt32 size = sizeof(rate);
        AudioObjectPropertyAddress prop = address(kAudioDevicePropertyNominalSampleRate);
        if (AudioObjectGetPropertyData(*source, &prop, 0, NULL, &size, &rate)) return -1;
        prop = address(kAudioDevicePropertyStreamFormat);
        prop.mScope = kAudioDevicePropertyScopeOutput;
        AudioStreamBasicDescription format = {};
        size = sizeof(format);
        if (AudioObjectGetPropertyData(*source, &prop, 0, NULL, &size, &format) ||
            format.mChannelsPerFrame != 2 || !(rate >= 16000 && rate <= 96000) ||
            rate != (int)rate) return -1;
        switch ((int)rate) {
            case 16000: case 24000: case 32000: case 44100:
            case 48000: case 88200: case 96000: return channel ? (int)rate : -3;
            default: return -1;
        }
    }
}
static inline NSDictionary *advChannelConfiguration(void) {
    return @{
        @kAudioAggregateDeviceUIDKey: channelUID,
        @kAudioAggregateDeviceNameKey: channelName,
        @kAudioAggregateDeviceSubDeviceListKey: @[@{@kAudioSubDeviceUIDKey: sourceUID}],
        @kAudioAggregateDeviceMainSubDeviceKey: sourceUID,
        @kAudioAggregateDeviceIsPrivateKey: @0,
        @kAudioAggregateDeviceIsStackedKey: @0
    };
}
