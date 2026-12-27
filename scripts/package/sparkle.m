#import <Cocoa/Cocoa.h>
#import <Sparkle/Sparkle.h>

static SPUUpdater *updater;
static void (*report)(int, uintptr_t);
static void (^pending)(BOOL);
static uintptr_t sequence, permission;
static void (^finishSession)(int);
static BOOL closing, uncertain;
static NSError *abortReason;

// Sparkle serializes a single session on the main thread. Bind both replies
// before crossing to GPUI. An error notification alone is not a completion.
static void requestPermit(void (^answer)(BOOL)) {
    if (closing || uncertain || finishSession || !updater.sessionInProgress) {
        answer(NO);
        return;
    }
    const uintptr_t request = ++sequence;
    pending = answer;
    permission = request;
    finishSession = ^(int result) {
        void (^deny)(BOOL) = pending;
        pending = nil;
        permission = 0;
        if (deny) deny(NO);
        report(result, request);
    };
    report(5, request);
}

@interface RDUserDriver : SPUStandardUserDriver <SPUUpdaterDelegate>
@end

@implementation RDUserDriver
- (void)updater:(SPUUpdater *)sender didFindValidUpdate:(SUAppcastItem *)item {
    report(3, 0);
}
- (void)updaterDidNotFindUpdate:(SPUUpdater *)sender error:(NSError *)error {
    report(2, 0);
}
- (void)updater:(SPUUpdater *)sender willDownloadUpdate:(SUAppcastItem *)item
    withRequest:(NSMutableURLRequest *)request {
    report(4, 0);
}
- (void)userDidCancelDownload:(SPUUpdater *)sender {
    report(0, 0);
}
- (void)updater:(SPUUpdater *)sender didAbortWithError:(NSError *)error {
    if (sender == updater && finishSession && !sender.sessionInProgress && sender.canCheckForUpdates)
        abortReason = error;
    if (error.code == SUNoUpdateError) report(2, 0);
    else if (error.code == SUInstallationCanceledError) report(0, 0);
    else report(6, 0);
#if RD_QA
    NSLog(@"ReadyDrop update failed %@", error);
#endif
}
- (void)updater:(SPUUpdater *)sender didFinishUpdateCycleForUpdateCheck:(SPUUpdateCheck)check
          error:(NSError *)error {
    // Successful completion can still mean an install is scheduled.
    if (sender != updater ||
        sender.sessionInProgress || !sender.canCheckForUpdates || !finishSession) return;
    void (^finish)(int) = finishSession;
    finishSession = nil;
    // A matched abort and finish are synchronous in Sparkle. Consume even
    // an inconclusive cycle so a subsequent abort cannot release its guard.
    BOOL stopped = error && error == abortReason && error.code != SUNoUpdateError;
    abortReason = nil;
    if (!stopped) {
        if (pending) {
            finish(6); // Never handed off. Deny the outstanding request.
            return;
        }
        uncertain = YES;
        report(6, 0);
        return;
    }
    finish(error.code == SUInstallationCanceledError ? 0 : 6);
}
- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item
                                 state:(SPUUserUpdateState *)state
                                 reply:(void (^)(SPUUserUpdateChoice))reply {
    void (^choose)(SPUUserUpdateChoice) = ^(SPUUserUpdateChoice choice) {
        if (choice == SPUUserUpdateChoiceInstall && state.stage == SPUUserUpdateStageInstalling) {
            requestPermit(^(BOOL ok) { reply(ok ? choice : SPUUserUpdateChoiceDismiss); });
        } else {
            if (choice != SPUUserUpdateChoiceInstall) report(0, 0);
            reply(choice);
        }
    };
#if RD_QA
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--qa-update"] && !item.informationOnlyUpdate) {
        NSLog(@"ReadyDrop offered %@", item.versionString);
        choose(SPUUserUpdateChoiceInstall);
        return;
    }
#endif
    [super showUpdateFoundWithAppcastItem:item state:state reply:choose];
}
- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    void (^choose)(SPUUserUpdateChoice) = ^(SPUUserUpdateChoice choice) {
        if (choice == SPUUserUpdateChoiceInstall) {
            requestPermit(^(BOOL ok) { reply(ok ? choice : SPUUserUpdateChoiceDismiss); });
        } else {
            report(0, 0);
            reply(choice);
        }
    };
#if RD_QA
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--qa-update"]) {
        NSLog(@"ReadyDrop waiting for work");
        choose(SPUUserUpdateChoiceInstall);
        return;
    }
#endif
    [super showReadyToInstallAndRelaunch:choose];
}
@end

bool rd_start_v2(void (*notify)(int, uintptr_t)) {
    static RDUserDriver *driver;
    report = notify;
    NSBundle *bundle = NSBundle.mainBundle;
    driver = [[RDUserDriver alloc] initWithHostBundle:bundle delegate:nil];
    updater = [[SPUUpdater alloc] initWithHostBundle:bundle applicationBundle:bundle
                                         userDriver:driver delegate:driver];
    NSError *error = nil;
    if (![updater startUpdater:&error]) {
        NSLog(@"ReadyDrop updater unavailable (%ld)", (long)error.code);
        return false;
    }
    return true;
}

bool rd_check(bool automatic) {
    if (!updater.canCheckForUpdates || closing || uncertain || finishSession) return false;
    if (automatic) [updater checkForUpdatesInBackground];
    else [updater checkForUpdates];
    return true;
}

void rd_resume_v2(bool granted, uintptr_t request) {
    void (^resume)(BOOL) = pending;
    if (!resume || permission != request) return;
    pending = nil;
    permission = 0;
    if (!granted) {finishSession = nil; abortReason = nil;}
#if RD_QA
    NSLog(@"ReadyDrop apply permit %d", granted);
#endif
    resume(granted);
}

void rd_close_v2(void) {
    closing = YES;
    rd_resume_v2(false, permission);
}
