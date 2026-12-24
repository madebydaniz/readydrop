#import <Cocoa/Cocoa.h>
#import <Sparkle/Sparkle.h>

static SPUUpdater *updater;
static void (*report)(int);
static void (^pending)(BOOL);
static BOOL approved;

@interface RDUserDriver : SPUStandardUserDriver <SPUUpdaterDelegate>
@end

@implementation RDUserDriver
- (void)updater:(SPUUpdater *)sender didFindValidUpdate:(SUAppcastItem *)item {
    report(3);
}
- (void)updaterDidNotFindUpdate:(SPUUpdater *)sender error:(NSError *)error {
    report(2);
}
- (void)updater:(SPUUpdater *)sender willDownloadUpdate:(SUAppcastItem *)item
    withRequest:(NSMutableURLRequest *)request {
    report(4);
}
- (void)userDidCancelDownload:(SPUUpdater *)sender {
    report(0);
}
- (void)updater:(SPUUpdater *)sender didAbortWithError:(NSError *)error {
    approved = NO;
    pending = nil;
    if (error.code == SUNoUpdateError) report(2);
    else if (error.code == SUInstallationCanceledError) report(0);
    else report(6);
#if RD_QA
    NSLog(@"ReadyDrop update failed %@", error);
#endif
}
- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item
                                 state:(SPUUserUpdateState *)state
                                 reply:(void (^)(SPUUserUpdateChoice))reply {
    void (^choose)(SPUUserUpdateChoice) = ^(SPUUserUpdateChoice choice) {
        if (choice == SPUUserUpdateChoiceInstall && state.stage == SPUUserUpdateStageInstalling) {
            pending = ^(BOOL ok) { reply(ok ? choice : SPUUserUpdateChoiceDismiss); };
            report(5);
        } else {
            if (choice != SPUUserUpdateChoiceInstall) report(0);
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
            pending = ^(BOOL ok) { reply(ok ? choice : SPUUserUpdateChoiceDismiss); };
            report(5);
        } else {
            report(0);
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

bool rd_start(void (*notify)(int)) {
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
    if (!updater.canCheckForUpdates || pending || approved) return false;
    if (automatic) [updater checkForUpdatesInBackground];
    else [updater checkForUpdates];
    return true;
}

void rd_resume(bool granted) {
    void (^resume)(BOOL) = pending;
    if (!resume) return;
    pending = nil;
    approved = granted;
#if RD_QA
    NSLog(@"ReadyDrop apply permit %d", granted);
#endif
    dispatch_async(dispatch_get_main_queue(), ^{ resume(granted); });
}
