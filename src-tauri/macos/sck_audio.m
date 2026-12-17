#import <CoreAudio/CoreAudio.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <Foundation/Foundation.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

#import <math.h>
#import <stdint.h>
#import <stdio.h>
#import <stdlib.h>
#import <string.h>

typedef void (*FolioSckAudioCallback)(
    void *user_data,
    uint32_t sample_rate,
    const float *mono_samples,
    uint32_t sample_count
);

typedef void (*FolioSckErrorCallback)(
    void *user_data,
    int32_t is_permission_denied,
    const char *message
);

static BOOL FolioIsPermissionError(NSError *error) {
    if (error == nil) {
        return NO;
    }
    if (error.code == -3801) {
        return YES;
    }
    NSString *desc = error.localizedDescription.lowercaseString ?: @"";
    return [desc containsString:@"declined"]
        || [desc containsString:@"permission"]
        || [desc containsString:@"tcc"]
        || [desc containsString:@"not permitted"]
        || [desc containsString:@"not authorized"];
}

API_AVAILABLE(macos(13.0))
@interface FolioSckCapture : NSObject <SCStreamDelegate, SCStreamOutput>

@property (nonatomic, strong) NSLock *lock;
@property (nonatomic, assign) BOOL stopped;
@property (nonatomic, assign) BOOL permissionRequested;
@property (nonatomic, strong, nullable) SCStream *stream;
@property (nonatomic, strong) dispatch_queue_t audioQueue;
@property (nonatomic, assign) void *userData;
@property (nonatomic, assign) FolioSckAudioCallback audioCb;
@property (nonatomic, assign) FolioSckErrorCallback errorCb;

@end

@implementation FolioSckCapture {
    void *_ablBuffer;
    size_t _ablBufferSize;
    float *_monoBuffer;
    size_t _monoBufferCap;
}

- (instancetype)initWithUserData:(void *)userData
                         audioCb:(FolioSckAudioCallback)audioCb
                         errorCb:(FolioSckErrorCallback)errorCb {
    self = [super init];
    if (self != nil) {
        _lock = [[NSLock alloc] init];
        _stopped = NO;
        _permissionRequested = NO;
        _audioQueue = dispatch_queue_create("com.folio.sck.audio", DISPATCH_QUEUE_SERIAL);
        _userData = userData;
        _audioCb = audioCb;
        _errorCb = errorCb;
        _ablBuffer = NULL;
        _ablBufferSize = 0;
        _monoBuffer = NULL;
        _monoBufferCap = 0;
    }
    return self;
}

- (void)dealloc {
    if (_ablBuffer != NULL) {
        free(_ablBuffer);
        _ablBuffer = NULL;
        _ablBufferSize = 0;
    }
    if (_monoBuffer != NULL) {
        free(_monoBuffer);
        _monoBuffer = NULL;
        _monoBufferCap = 0;
    }
}

- (void)emitError:(nullable NSError *)error fallback:(NSString *)fallback {
    BOOL isPerm = FolioIsPermissionError(error);
    if (isPerm && !self.permissionRequested) {
        self.permissionRequested = YES;
        CGRequestScreenCaptureAccess();
    }

    NSString *msg = error.localizedDescription.length > 0 ? error.localizedDescription : fallback;
    if (error != nil) {
        fprintf(
            stderr,
            "[sck] domain=%s code=%ld desc=%s\n",
            error.domain.UTF8String ?: "unknown",
            (long)error.code,
            msg.UTF8String ?: ""
        );
    } else {
        fprintf(stderr, "[sck] error=%s\n", msg.UTF8String ?: "");
    }

    [self.lock lock];
    BOOL canEmit = !self.stopped && self.errorCb != NULL;
    FolioSckErrorCallback cb = self.errorCb;
    void *ud = self.userData;
    if (canEmit) {
        cb(ud, isPerm ? 1 : 0, msg.UTF8String ?: "");
    }
    [self.lock unlock];
}

- (void)start {
    __weak typeof(self) weakSelf = self;
    [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                                              onScreenWindowsOnly:YES
                                                completionHandler:^(SCShareableContent * _Nullable content, NSError * _Nullable error) {
        FolioSckCapture *strongSelf = weakSelf;
        if (strongSelf == nil) {
            return;
        }

        [strongSelf.lock lock];
        BOOL alreadyStopped = strongSelf.stopped;
        [strongSelf.lock unlock];
        if (alreadyStopped) {
            return;
        }

        if (error != nil || content == nil) {
            [strongSelf emitError:error fallback:@"Failed to enumerate ScreenCaptureKit shareable content."];
            return;
        }

        SCDisplay *display = content.displays.firstObject;
        if (display == nil) {
            [strongSelf emitError:nil fallback:@"No display found for ScreenCaptureKit audio capture"];
            return;
        }

        SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
        SCStreamConfiguration *config = [[SCStreamConfiguration alloc] init];
        config.capturesAudio = YES;
        config.excludesCurrentProcessAudio = YES;
        config.sampleRate = 48000;
        config.channelCount = 2;
        config.width = 2;
        config.height = 2;
        config.showsCursor = NO;
        config.minimumFrameInterval = CMTimeMake(10, 1);

        SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:strongSelf];
        NSError *addErr = nil;
        if (![stream addStreamOutput:strongSelf
                                type:SCStreamOutputTypeAudio
                  sampleHandlerQueue:strongSelf.audioQueue
                               error:&addErr]) {
            [strongSelf emitError:addErr fallback:@"Failed to attach ScreenCaptureKit audio output."];
            return;
        }

        [strongSelf.lock lock];
        if (strongSelf.stopped) {
            [strongSelf.lock unlock];
            return;
        }
        strongSelf.stream = stream;
        [strongSelf.lock unlock];

        [stream startCaptureWithCompletionHandler:^(NSError * _Nullable startErr) {
            if (startErr != nil) {
                [strongSelf emitError:startErr fallback:@"Failed to start ScreenCaptureKit audio capture."];
            }
        }];
    }];
}

- (float *)ensureMonoBufferCapacity:(size_t)frames {
    if (frames > _monoBufferCap) {
        size_t newCap = frames;
        float *newBuf = (float *)realloc(_monoBuffer, newCap * sizeof(float));
        if (newBuf == NULL) {
            return NULL;
        }
        _monoBuffer = newBuf;
        _monoBufferCap = newCap;
    }
    memset(_monoBuffer, 0, frames * sizeof(float));
    return _monoBuffer;
}

- (void)mixFloat32Buffers:(const AudioBufferList *)abl
                numFrames:(size_t)numFrames
                     mono:(float *)mono {
    UInt32 bufCount = abl->mNumberBuffers;
    if (bufCount == 1) {
        const AudioBuffer *buf = &abl->mBuffers[0];
        if (buf->mData == NULL) {
            return;
        }
        size_t channels = buf->mNumberChannels > 0 ? (size_t)buf->mNumberChannels : 1;
        size_t totalSamples = (size_t)buf->mDataByteSize / sizeof(float);
        size_t frames = totalSamples / channels;
        if (frames > numFrames) {
            frames = numFrames;
        }
        const float *ptr = (const float *)buf->mData;
        if (channels == 1) {
            memcpy(mono, ptr, frames * sizeof(float));
        } else {
            float inv = 1.0f / (float)channels;
            for (size_t f = 0; f < frames; f++) {
                float sum = 0.0f;
                size_t base = f * channels;
                for (size_t c = 0; c < channels; c++) {
                    sum += ptr[base + c];
                }
                mono[f] = sum * inv;
            }
        }
        return;
    }

    size_t totalChannels = 0;
    for (UInt32 i = 0; i < bufCount; i++) {
        if (abl->mBuffers[i].mData != NULL) {
            totalChannels += abl->mBuffers[i].mNumberChannels > 0 ? (size_t)abl->mBuffers[i].mNumberChannels : 1;
        }
    }
    if (totalChannels == 0) {
        return;
    }
    float inv = 1.0f / (float)totalChannels;
    for (UInt32 i = 0; i < bufCount; i++) {
        const AudioBuffer *buf = &abl->mBuffers[i];
        if (buf->mData == NULL) {
            continue;
        }
        size_t channels = buf->mNumberChannels > 0 ? (size_t)buf->mNumberChannels : 1;
        size_t totalSamples = (size_t)buf->mDataByteSize / sizeof(float);
        size_t frames = totalSamples / channels;
        if (frames > numFrames) {
            frames = numFrames;
        }
        const float *ptr = (const float *)buf->mData;
        if (channels == 1) {
            for (size_t f = 0; f < frames; f++) {
                mono[f] += ptr[f] * inv;
            }
        } else {
            for (size_t f = 0; f < frames; f++) {
                size_t base = f * channels;
                for (size_t c = 0; c < channels; c++) {
                    mono[f] += ptr[base + c] * inv;
                }
            }
        }
    }
}

- (void)mixInt16Buffers:(const AudioBufferList *)abl
              numFrames:(size_t)numFrames
                   mono:(float *)mono {
    UInt32 bufCount = abl->mNumberBuffers;
    size_t totalChannels = 0;
    for (UInt32 i = 0; i < bufCount; i++) {
        if (abl->mBuffers[i].mData != NULL) {
            totalChannels += abl->mBuffers[i].mNumberChannels > 0 ? (size_t)abl->mBuffers[i].mNumberChannels : 1;
        }
    }
    if (totalChannels == 0) {
        return;
    }
    float inv = (1.0f / 32768.0f) / (float)totalChannels;
    for (UInt32 i = 0; i < bufCount; i++) {
        const AudioBuffer *buf = &abl->mBuffers[i];
        if (buf->mData == NULL) {
            continue;
        }
        size_t channels = buf->mNumberChannels > 0 ? (size_t)buf->mNumberChannels : 1;
        size_t totalSamples = (size_t)buf->mDataByteSize / sizeof(int16_t);
        size_t frames = totalSamples / channels;
        if (frames > numFrames) {
            frames = numFrames;
        }
        const int16_t *ptr = (const int16_t *)buf->mData;
        for (size_t f = 0; f < frames; f++) {
            size_t base = f * channels;
            for (size_t c = 0; c < channels; c++) {
                mono[f] += (float)ptr[base + c] * inv;
            }
        }
    }
}

- (void)mixInt32Buffers:(const AudioBufferList *)abl
              numFrames:(size_t)numFrames
                   mono:(float *)mono {
    UInt32 bufCount = abl->mNumberBuffers;
    size_t totalChannels = 0;
    for (UInt32 i = 0; i < bufCount; i++) {
        if (abl->mBuffers[i].mData != NULL) {
            totalChannels += abl->mBuffers[i].mNumberChannels > 0 ? (size_t)abl->mBuffers[i].mNumberChannels : 1;
        }
    }
    if (totalChannels == 0) {
        return;
    }
    float inv = (1.0f / 2147483648.0f) / (float)totalChannels;
    for (UInt32 i = 0; i < bufCount; i++) {
        const AudioBuffer *buf = &abl->mBuffers[i];
        if (buf->mData == NULL) {
            continue;
        }
        size_t channels = buf->mNumberChannels > 0 ? (size_t)buf->mNumberChannels : 1;
        size_t totalSamples = (size_t)buf->mDataByteSize / sizeof(int32_t);
        size_t frames = totalSamples / channels;
        if (frames > numFrames) {
            frames = numFrames;
        }
        const int32_t *ptr = (const int32_t *)buf->mData;
        for (size_t f = 0; f < frames; f++) {
            size_t base = f * channels;
            for (size_t c = 0; c < channels; c++) {
                mono[f] += (float)ptr[base + c] * inv;
            }
        }
    }
}

- (void)stream:(SCStream *)stream
didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
        ofType:(SCStreamOutputType)type {
    (void)stream;
    if (type != SCStreamOutputTypeAudio) {
        return;
    }
    if (!CMSampleBufferDataIsReady(sampleBuffer)) {
        return;
    }

    CMFormatDescriptionRef formatDesc = CMSampleBufferGetFormatDescription(sampleBuffer);
    if (formatDesc == NULL) {
        return;
    }
    const AudioStreamBasicDescription *asbd = CMAudioFormatDescriptionGetStreamBasicDescription(formatDesc);
    if (asbd == NULL) {
        return;
    }

    double roundedRate = round(asbd->mSampleRate);
    if (roundedRate < 8000.0 || roundedRate > 192000.0) {
        return;
    }
    uint32_t sampleRate = (uint32_t)roundedRate;

    CMItemCount itemFrames = CMSampleBufferGetNumSamples(sampleBuffer);
    if (itemFrames <= 0) {
        return;
    }
    size_t numFrames = (size_t)itemFrames;

    size_t neededSize = 0;
    OSStatus sizeStatus = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sampleBuffer,
        &neededSize,
        NULL,
        0,
        NULL,
        NULL,
        kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
        NULL
    );
    if ((sizeStatus != noErr && neededSize == 0) || neededSize == 0) {
        return;
    }

    if (neededSize > _ablBufferSize) {
        void *newBuf = NULL;
        if (posix_memalign(&newBuf, 16, neededSize) != 0 || newBuf == NULL) {
            return;
        }
        free(_ablBuffer);
        _ablBuffer = newBuf;
        _ablBufferSize = neededSize;
    }

    CMBlockBufferRef blockBuffer = NULL;
    AudioBufferList *abl = (AudioBufferList *)_ablBuffer;
    OSStatus status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sampleBuffer,
        NULL,
        abl,
        neededSize,
        NULL,
        NULL,
        kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
        &blockBuffer
    );
    if (status != noErr || abl->mNumberBuffers == 0) {
        if (blockBuffer != NULL) {
            CFRelease(blockBuffer);
        }
        return;
    }

    BOOL isFloat = (asbd->mFormatFlags & kAudioFormatFlagIsFloat) != 0;
    BOOL isSignedInt = (asbd->mFormatFlags & kAudioFormatFlagIsSignedInteger) != 0;
    UInt32 bits = asbd->mBitsPerChannel;

    float *mono = [self ensureMonoBufferCapacity:numFrames];
    if (mono == NULL) {
        if (blockBuffer != NULL) {
            CFRelease(blockBuffer);
        }
        return;
    }

    BOOL supported = YES;
    if (isFloat && bits == 32) {
        [self mixFloat32Buffers:abl numFrames:numFrames mono:mono];
    } else if (isSignedInt && bits == 16) {
        [self mixInt16Buffers:abl numFrames:numFrames mono:mono];
    } else if (isSignedInt && bits == 32) {
        [self mixInt32Buffers:abl numFrames:numFrames mono:mono];
    } else {
        supported = NO;
    }

    if (blockBuffer != NULL) {
        CFRelease(blockBuffer);
        blockBuffer = NULL;
    }

    if (!supported) {
        return;
    }

    [self.lock lock];
    if (!self.stopped && self.audioCb != NULL) {
        self.audioCb(self.userData, sampleRate, mono, (uint32_t)numFrames);
    }
    [self.lock unlock];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    (void)stream;
    [self emitError:error fallback:@"ScreenCaptureKit audio stream stopped unexpectedly."];
}

@end

void *folio_sck_start(
    void *user_data,
    FolioSckAudioCallback audio_cb,
    FolioSckErrorCallback error_cb
) {
    if (@available(macOS 13.0, *)) {
        @autoreleasepool {
            FolioSckCapture *cap = [[FolioSckCapture alloc] initWithUserData:user_data
                                                                     audioCb:audio_cb
                                                                     errorCb:error_cb];
            [cap start];
            return (__bridge_retained void *)cap;
        }
    } else {
        if (error_cb != NULL) {
            error_cb(
                user_data,
                0,
                "macOS 13.0 or later is required for ScreenCaptureKit system audio capture"
            );
        }
        return NULL;
    }
}

void folio_sck_stop(void *handle) {
    if (handle == NULL) {
        return;
    }
    if (@available(macOS 13.0, *)) {
        @autoreleasepool {
            FolioSckCapture *cap = (__bridge_transfer FolioSckCapture *)handle;
            [cap.lock lock];
            cap.stopped = YES;
            cap.audioCb = NULL;
            cap.errorCb = NULL;
            cap.userData = NULL;
            SCStream *stream = cap.stream;
            cap.stream = nil;
            [cap.lock unlock];

            if (stream != nil) {
                dispatch_semaphore_t sema = dispatch_semaphore_create(0);
                [stream stopCaptureWithCompletionHandler:^(NSError * _Nullable error) {
                    (void)error;
                    dispatch_semaphore_signal(sema);
                }];
                dispatch_semaphore_wait(sema, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC));
            }
        }
    }
}
