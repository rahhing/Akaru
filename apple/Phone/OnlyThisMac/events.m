#import <AVFAudio/AVFAudio.h>
#import <MediaPlayer/MediaPlayer.h>
#import <UIKit/UIKit.h>
#import <UserNotifications/UserNotifications.h>
#import <notify.h>
#import <objc/runtime.h>
#import <sys/resource.h>

static const NSTimeInterval SOON = 10;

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

static void keep_notifications_quiet(void) {
    Method ring = class_getInstanceMethod(UNMutableNotificationContent.class, @selector(setSound:));
    IMP silence = imp_implementationWithBlock(^(id content, id sound) {
      (void)content;
      (void)sound;
    });

    method_setImplementation(ring, silence);
}

static NSTimeInterval wait_of(UNNotificationRequest *reminder) {
    return [reminder.trigger isKindOfClass:UNTimeIntervalNotificationTrigger.class]
               ? ((UNTimeIntervalNotificationTrigger *)reminder.trigger).timeInterval
               : 0;
}

static void read_reminders(void (^read)(NSArray<UNNotificationRequest *> *reminders)) {
    [UNUserNotificationCenter.currentNotificationCenter
        getPendingNotificationRequestsWithCompletionHandler:^(
            NSArray<UNNotificationRequest *> *planned) {
          NSArray *sorted = [planned sortedArrayUsingComparator:^(id one, id other) {
            return [@(wait_of(one)) compare:@(wait_of(other))];
          }];

          dispatch_async(dispatch_get_main_queue(), ^{
            read(sorted);
          });
        }];
}

static void hurry_the_next_reminder(void) {
    read_reminders(^(NSArray<UNNotificationRequest *> *reminders) {
      UNNotificationRequest *next = reminders.firstObject;
      UNNotificationTrigger *soon =
          [UNTimeIntervalNotificationTrigger triggerWithTimeInterval:SOON repeats:NO];

      if (next != nil) {
          [UNUserNotificationCenter.currentNotificationCenter
              addNotificationRequest:[UNNotificationRequest requestWithIdentifier:next.identifier
                                                                          content:next.content
                                                                          trigger:soon]
               withCompletionHandler:nil];
      }
    });
}

static void forget_the_reminders(void) {
    [UNUserNotificationCenter.currentNotificationCenter removeAllPendingNotificationRequests];
    [UNUserNotificationCenter.currentNotificationCenter removeAllDeliveredNotifications];
}

static void write_state(NSArray<UNNotificationRequest *> *planned) {
    NSDictionary *playing = MPNowPlayingInfoCenter.defaultCenter.nowPlayingInfo;
    MPRemoteCommandCenter *buttons = MPRemoteCommandCenter.sharedCommandCenter;
    NSString *home = @(getenv("HOME"));
    BOOL songs = buttons.previousTrackCommand.enabled || buttons.nextTrackCommand.enabled;
    BOOL jumps = buttons.skipBackwardCommand.enabled && buttons.skipForwardCommand.enabled;
    NSMutableArray *reminders = [NSMutableArray array];
    struct rlimit files = {0};

    getrlimit(RLIMIT_NOFILE, &files);

    for (UNNotificationRequest *reminder in planned) {
        BOOL rings = reminder.content.sound != nil;

        [reminders addObject:@{
            @"title" : reminder.content.title,
            @"text" : reminder.content.body,
            @"wait" : @(wait_of(reminder)),
            @"rings" : @(rings)
        }];
    }

    NSDictionary *state = @{
        @"files" : @(files.rlim_cur),
        @"awake" : @(UIApplication.sharedApplication.isIdleTimerDisabled),
        @"title" : playing[MPMediaItemPropertyTitle] ?: @"",
        @"artist" : playing[MPMediaItemPropertyArtist] ?: @"",
        @"rate" : playing[MPNowPlayingInfoPropertyPlaybackRate] ?: @0,
        @"playback" : @(MPNowPlayingInfoCenter.defaultCenter.playbackState),
        @"songs" : @(songs),
        @"jumps" : @(jumps),
        @"reminders" : reminders
    };

    [[NSJSONSerialization dataWithJSONObject:state options:0 error:nil]
        writeToFile:[home stringByAppendingPathComponent:@"state.json"]
         atomically:YES];
}

static void describe(void) {
    read_reminders(^(NSArray<UNNotificationRequest *> *reminders) {
      write_state(reminders);
    });
}

static void on(const char *name, void (*act)(void)) {
    int token;

    notify_register_dispatch(name, &token, dispatch_get_main_queue(), ^(int heard) {
      (void)heard;
      act();
    });
}

__attribute__((constructor)) static void listen_to_the_test(void) {
    keep_notifications_quiet();
    on("app.akaru.mobile.tests.call", begin_call);
    on("app.akaru.mobile.tests.hang-up", end_call);
    on("app.akaru.mobile.tests.unplug", take_headphones_out);
    on("app.akaru.mobile.tests.hurry", hurry_the_next_reminder);
    on("app.akaru.mobile.tests.forget", forget_the_reminders);
    on("app.akaru.mobile.tests.describe", describe);
}
