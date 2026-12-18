// Publish a single-member Core Audio aggregate for dictation apps.
// Audio stays on BlackHole. No default device, gain, or sample rate changes.
#import "ADVAudioDevices.h"

static BOOL inspecting;
static int problem(const char *code, const char *message) {
    if (inspecting) {
        puts(code);
        return 0;
    }
    fprintf(stderr, "%s\n", message);
    return 1;
}

static int fail(const char *message) {
    return problem("unavailable", message);
}

static int run(NSString *command) {
    if ([command isEqual:@"inspect"]) {
        inspecting = YES;
        command = @"status";
    }
    if (![command isEqual:@"status"] && ![command isEqual:@"create"] &&
        ![command isEqual:@"remove"]) return fail("Usage: adv-channel [inspect|status|create|remove]");

    AudioDeviceID source, channel;
    switch (findADVDevices(&source, &channel)) {
        case -1: return fail("无法读取 Core Audio 设备。");
        case -2: return problem("conflict", "BlackHole 2ch 名称或标识冲突。已停止。");
        case -3: return problem("conflict", "ADV 2ch 名称或标识冲突。保留已有设备。");
        case -4: return problem("conflict", "ADV 2ch 成员已变更。保留已有设备。");
    }
    OSStatus status = noErr;
    if ([command isEqual:@"remove"]) {
        if (!channel) return 0;
        status = AudioHardwareDestroyAggregateDevice(channel);
    } else {
        if (!source) return problem("missingDriver", "请先安装并启用 BlackHole 2ch。");
        if (channel) {
            puts(inspecting ? "ready" : "ADV 2ch 已就绪。唯一成员为 BlackHole 2ch。");
            return 0;
        }
        if (![command isEqual:@"create"]) return problem("missingChannel", "尚未创建 ADV 2ch。");
        NSDictionary *config = advChannelConfiguration();
        status = AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)config, &channel);
    }
    if (status) {
        fprintf(stderr, "Core Audio OSStatus=%d\n", (int)status);
        return 1;
    }
    if ([command isEqual:@"remove"]) {
        puts("已移除 ADV 2ch。");
        return 0;
    }
    usleep(500000);
    return run(@"status");
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        return run(argc == 1 ? @"status" : argc == 2 ? @(argv[1]) : @"");
    }
}

