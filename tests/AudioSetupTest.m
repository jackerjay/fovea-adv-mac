// No real AudioHardware calls. Only link Foundation. A new Core Audio write
// outside this fake fails the test build instead of touching system devices.
#import <Foundation/Foundation.h>
#import <CoreAudio/CoreAudio.h>
#include <assert.h>
static NSArray<NSArray *> *graph;
static NSDictionary *aggregate;
static UInt32 channels=2,creates;
static Float64 rate=48000;
static BOOL failCreate;
static OSStatus countDevices(AudioObjectID obj,const AudioObjectPropertyAddress *p,UInt32 n,
                             const void *q,UInt32 *size) {
    assert(obj==kAudioObjectSystemObject && p->mSelector==kAudioHardwarePropertyDevices);
    *size=(UInt32)graph.count*sizeof(AudioDeviceID);
    return 0;
}
static OSStatus readDevice(AudioObjectID obj,const AudioObjectPropertyAddress *p,UInt32 n,
                           const void *q,UInt32 *size,void *out) {
    if (p->mSelector==kAudioHardwarePropertyDevices) {
        for (unsigned i=0;i<graph.count;i++) ((AudioDeviceID *)out)[i]=i+10;
        return 0;
    }
    NSArray *entry=graph[obj-10];
    id value;
    switch(p->mSelector) {
        case kAudioObjectPropertyName: value=entry[0];break;
        case kAudioDevicePropertyDeviceUID: value=entry[1];break;
        case kAudioAggregateDevicePropertyComposition: value=aggregate;break;
        case kAudioDevicePropertyNominalSampleRate: *(Float64 *)out=rate;return 0;
        case kAudioDevicePropertyStreamFormat:
            assert(p->mScope==kAudioDevicePropertyScopeOutput);
            ((AudioStreamBasicDescription *)out)->mChannelsPerFrame=channels;return 0;
        default: assert(0);return -1;
    }
    *(CFTypeRef *)out=CFBridgingRetain(value);
    return 0;
}
static OSStatus makeDevice(CFDictionaryRef config,AudioDeviceID *channel) {
    ++creates;
    if(failCreate)return -1;
    aggregate=(__bridge NSDictionary *)config;
    assert([aggregate[@kAudioAggregateDeviceNameKey] isEqual:@"ADV 2ch"]);
    assert([aggregate[@kAudioAggregateDeviceUIDKey] isEqual:@"org.dot.cardputer.adv.loopback.aggregate.v1"]);
    assert([aggregate[@kAudioAggregateDeviceMainSubDeviceKey] isEqual:@"BlackHole2ch_UID"]);
    assert([aggregate[@kAudioAggregateDeviceSubDeviceListKey] count]==1);
    graph=[graph arrayByAddingObject:@[aggregate[@kAudioAggregateDeviceNameKey],aggregate[@kAudioAggregateDeviceUIDKey]]];
    *channel=(AudioDeviceID)graph.count+9;
    return 0;
}
#define AudioObjectGetPropertyDataSize countDevices
#define AudioObjectGetPropertyData readDevice
#define AudioHardwareCreateAggregateDevice makeDevice
#import "../platform/macos/AudioSetup.m"

int main(void) {
    @autoreleasepool {
        NSArray *other=@[@"MiRemoteV 2ch",@"existing"];
        NSArray *driver=@[sourceName,sourceUID];
        NSArray *channel=@[channelName,channelUID];
        graph=@[other];
        assert(fovea_audio_create()==-2);
        graph=@[other,@[sourceName,@"wrong"]];
        assert(fovea_audio_create()==-4);
        graph=@[other,driver,driver];
        assert(fovea_audio_create()==-4);
        graph=@[other,driver,@[channelName,@"wrong"]];
        assert(fovea_audio_create()==-4);
        graph=@[other,driver,channel];
        aggregate=@{@kAudioAggregateDeviceSubDeviceListKey:@[@{@kAudioSubDeviceUIDKey:@"existing"}]};
        assert(fovea_audio_create()==-4);
        NSMutableDictionary *tapped=[advChannelConfiguration() mutableCopy];
        tapped[@kAudioAggregateDeviceTapListKey]=@[@"tap"];
        aggregate=tapped;
        assert(fovea_audio_create()==-4);
        graph=@[other,driver];
        channels=1;assert(fovea_audio_create()==-1);
        channels=2;rate=65000;assert(fovea_audio_create()==-1);
        rate=48000;assert(fovea_audio_inspect()==-3 && creates==0);
        failCreate=YES;assert(fovea_audio_create()==-3 && creates==1);
        failCreate=NO;assert(fovea_audio_create()==48000 && creates==2);
        assert(fovea_audio_inspect()==48000 && fovea_audio_create()==48000 && creates==2);
        assert(([graph isEqual:@[other,driver,channel]]));
        puts("PASS Core Audio fixture: missing driver, UID/name conflicts, duplicate, invalid member, tap, format, failure, creation, reuse and MiRemoteV retained");
    }
}
