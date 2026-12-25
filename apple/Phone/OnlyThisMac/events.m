#import <AVFAudio/AVFAudio.h>
#import <MediaPlayer/MediaPlayer.h>
#import <UIKit/UIKit.h>
#import <notify.h>
#import <sys/resource.h>

static void announce(NSNotificationName name, NSDictionary *words) {
    [NSNotificationCenter.defaultCenter postNotificationName:name
                                                      object:AVAudioSession.sharedInstance
                                                    userInfo:words];
}

static void begin_call(void) {
    announce(AVAudioSessionInterruptionNotification,
             @{AVAudioSessionInterruptionTypeKey : @(AVAudioSessionInterruptionTypeBegan)});
}

static void end_call(void) {
    announce(AVAudioSessionInterruptionNotification, @{
        AVAudioSessionInterruptionTypeKey : @(AVAudioSessionInterruptionTypeEnded),
        AVAudioSessionInterruptionOptionKey : @(AVAudioSessionInterruptionOptionShouldResume)
    });
}

static void take_headphones_out(void) {
    announce(AVAudioSessionRouteChangeNotification, @{
        AVAudioSessionRouteChangeReasonKey :
            @(AVAudioSessionRouteChangeReasonOldDeviceUnavailable)
    });
}

static void describe(void) {
    NSDictionary *playing = MPNowPlayingInfoCenter.defaultCenter.nowPlayingInfo;
    MPRemoteCommandCenter *buttons = MPRemoteCommandCenter.sharedCommandCenter;
    NSString *home = @(getenv("HOME"));
    BOOL songs = buttons.previousTrackCommand.enabled || buttons.nextTrackCommand.enabled;
    BOOL jumps = buttons.skipBackwardCommand.enabled && buttons.skipForwardCommand.enabled;
    struct rlimit files = {0};

    getrlimit(RLIMIT_NOFILE, &files);

    NSDictionary *state = @{
        @"files" : @(files.rlim_cur),
        @"awake" : @(UIApplication.sharedApplication.isIdleTimerDisabled),
        @"title" : playing[MPMediaItemPropertyTitle] ?: @"",
        @"artist" : playing[MPMediaItemPropertyArtist] ?: @"",
        @"rate" : playing[MPNowPlayingInfoPropertyPlaybackRate] ?: @0,
        @"playback" : @(MPNowPlayingInfoCenter.defaultCenter.playbackState),
        @"songs" : @(songs),
        @"jumps" : @(jumps)
    };

    [[NSJSONSerialization dataWithJSONObject:state options:0 error:nil]
        writeToFile:[home stringByAppendingPathComponent:@"state.json"]
         atomically:YES];
}

static void on(const char *name, void (*act)(void)) {
    int token;

    notify_register_dispatch(name, &token, dispatch_get_main_queue(), ^(int heard) {
      (void)heard;
      act();
    });
}

__attribute__((constructor)) static void listen_to_the_test(void) {
    on("app.akaru.mobile.tests.call", begin_call);
    on("app.akaru.mobile.tests.hang-up", end_call);
    on("app.akaru.mobile.tests.unplug", take_headphones_out);
    on("app.akaru.mobile.tests.describe", describe);
}
