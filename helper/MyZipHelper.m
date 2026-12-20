#import <Cocoa/Cocoa.h>

NS_ASSUME_NONNULL_BEGIN

@interface MyZipHelperDelegate : NSObject <NSApplicationDelegate>
@property (nonatomic, strong) NSMutableArray<NSURL *> *pendingFileURLs;
@property (nonatomic, assign) BOOL didFinishLaunching;
@property (nonatomic, assign) BOOL didStartProcessing;
@property (nonatomic, assign) NSUInteger processGeneration;
@end

@implementation MyZipHelperDelegate

- (instancetype)init {
    self = [super init];
    if (self) {
        _pendingFileURLs = [NSMutableArray array];
    }
    return self;
}

#pragma mark - Archive Detection

- (BOOL)isASCIIDigitString:(NSString *)value {
    if (value.length == 0) {
        return NO;
    }
    for (NSUInteger i = 0; i < value.length; i++) {
        unichar ch = [value characterAtIndex:i];
        if (ch < '0' || ch > '9') {
            return NO;
        }
    }
    return YES;
}

- (BOOL)isKnownArchiveURL:(NSURL *)url {
    if (!url.isFileURL || url.path.length == 0) {
        return NO;
    }
    if (url.hasDirectoryPath) {
        return NO;
    }

    NSNumber *isDirectory = nil;
    if ([url getResourceValue:&isDirectory forKey:NSURLIsDirectoryKey error:nil] && isDirectory.boolValue) {
        return NO;
    }

    NSString *lower = url.lastPathComponent.lowercaseString;
    if (lower.length == 0) {
        return NO;
    }

    // Strip split-volume numeric suffix (e.g. `.001` / `.002`) when base contains `.`,
    // mirroring MyZip Core `ArchiveFormat::from_path`.
    NSRange lastDot = [lower rangeOfString:@"." options:NSBackwardsSearch];
    if (lastDot.location != NSNotFound) {
        NSString *base = [lower substringToIndex:lastDot.location];
        NSString *suffix = [lower substringFromIndex:lastDot.location + 1];
        if (suffix.length == 3 && [base rangeOfString:@"."].location != NSNotFound &&
            [self isASCIIDigitString:suffix]) {
            lower = base;
        }
    }

    if ([lower hasSuffix:@".tar.gz"] || [lower hasSuffix:@".tgz"] ||
        [lower hasSuffix:@".tar.xz"] || [lower hasSuffix:@".txz"] ||
        [lower hasSuffix:@".tar.bz2"] || [lower hasSuffix:@".tbz2"] || [lower hasSuffix:@".tbz"] ||
        [lower hasSuffix:@".tar.zst"] || [lower hasSuffix:@".tzst"]) {
        return YES;
    }

    static NSSet<NSString *> *knownExtensions = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        knownExtensions = [NSSet setWithArray:@[
            @"7z", @"zip", @"jar", @"war", @"ear", @"ipa", @"apk", @"epub", @"cbz",
            @"tar", @"rar", @"cbr", @"gz", @"gzip", @"bz2", @"bzip2", @"xz",
            @"zst", @"zstd", @"iso", @"udf", @"dmg", @"cab", @"wim", @"esd", @"swm",
            @"arj", @"lzh", @"lha",
        ]];
    });
    return [knownExtensions containsObject:lower.pathExtension];
}

#pragma mark - URL Construction

- (NSString *)percentEncodeQueryValue:(NSString *)value {
    static NSCharacterSet *allowedSet = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        allowedSet = [NSCharacterSet characterSetWithCharactersInString:
            @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~/"];
    });
    return [value stringByAddingPercentEncodingWithAllowedCharacters:allowedSet] ?: @"";
}

- (nullable NSURL *)buildDispatchURLForFilePath:(NSString *)path {
    if (path.length == 0) {
        return nil;
    }
    NSURLComponents *components = [[NSURLComponents alloc] init];
    components.scheme = @"myzip";
    components.host = @"double-click";
    components.percentEncodedQuery = [NSString stringWithFormat:@"path=%@",
                                      [self percentEncodeQueryValue:path]];
    return components.URL;
}

- (NSArray<NSURL *> *)buildDispatchURLsForFileURLs:(NSArray<NSURL *> *)fileURLs {
    NSMutableArray<NSURL *> *dispatchURLs = [NSMutableArray array];
    for (NSURL *fileURL in fileURLs) {
        if (![self isKnownArchiveURL:fileURL]) {
            continue;
        }
        NSURL *dispatchURL = [self buildDispatchURLForFilePath:fileURL.path];
        if (dispatchURL != nil) {
            [dispatchURLs addObject:dispatchURL];
        }
    }
    return dispatchURLs;
}

#pragma mark - Host Application Discovery

- (nullable NSURL *)helperBundleURL {
    return [NSBundle mainBundle].bundleURL;
}

- (nullable NSURL *)hostApplicationBundleURL {
    NSURL *selfBundleURL = [self helperBundleURL];
    if (selfBundleURL == nil) {
        return nil;
    }
    NSString *standardizedSelfPath = selfBundleURL.path.stringByStandardizingPath;
    NSURL *cursor = selfBundleURL;
    for (NSUInteger depth = 0; depth < 6 && cursor != nil; depth++) {
        cursor = [cursor URLByDeletingLastPathComponent];
        if (cursor == nil) {
            break;
        }
        if ([[cursor pathExtension] caseInsensitiveCompare:@"app"] != NSOrderedSame) {
            continue;
        }
        if ([[cursor.path stringByStandardizingPath] isEqualToString:standardizedSelfPath]) {
            continue;
        }
        return cursor;
    }
    return nil;
}

- (NSWorkspaceOpenConfiguration *)openURLConfiguration {
    NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
    config.activates = NO;
    config.addsToRecentItems = NO;
    return config;
}

#pragma mark - Dispatch

- (void)dispatchURLs:(NSArray<NSURL *> *)dispatchURLs {
    NSArray<NSURL *> *urlsToOpen = [dispatchURLs copy];
    NSURL *mainAppURL = [self hostApplicationBundleURL];
    if (mainAppURL == nil) {
        mainAppURL = [[NSWorkspace sharedWorkspace] URLForApplicationToOpenURL:urlsToOpen.firstObject];
    }

    if (mainAppURL != nil) {
        NSWorkspaceOpenConfiguration *config = [self openURLConfiguration];
        [[NSWorkspace sharedWorkspace] openURLs:urlsToOpen
                           withApplicationAtURL:mainAppURL
                                  configuration:config
                              completionHandler:^(NSRunningApplication * _Nullable app, NSError * _Nullable error) {
            (void)app;
            dispatch_async(dispatch_get_main_queue(), ^{
                if (error != nil) {
                    NSLog(@"[MyZipHelper] openURLs withApplicationAtURL failed: %@ (appURL=%@); falling back to openURL:",
                          error, mainAppURL.path);
                    for (NSURL *dispatchURL in urlsToOpen) {
                        [[NSWorkspace sharedWorkspace] openURL:dispatchURL];
                    }
                }
                [NSApp terminate:nil];
            });
        }];
        return;
    }

    NSLog(@"[MyZipHelper] Host application bundle URL not found; falling back to openURL:");
    for (NSURL *dispatchURL in urlsToOpen) {
        [[NSWorkspace sharedWorkspace] openURL:dispatchURL];
    }
    [NSApp terminate:nil];
}

- (void)processPendingFileURLs {
    if (self.didStartProcessing) {
        return;
    }
    self.didStartProcessing = YES;

    NSArray<NSURL *> *incomingURLs = [self.pendingFileURLs copy];
    [self.pendingFileURLs removeAllObjects];

    NSArray<NSURL *> *dispatchURLs = [self buildDispatchURLsForFileURLs:incomingURLs];
    if (dispatchURLs.count == 0) {
        [NSApp terminate:nil];
        return;
    }
    [self dispatchURLs:dispatchURLs];
}

- (void)scheduleProcessAfterDelay:(NSTimeInterval)delay {
    self.processGeneration += 1;
    NSUInteger generation = self.processGeneration;
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        MyZipHelperDelegate *strongSelf = weakSelf;
        if (strongSelf == nil || strongSelf.didStartProcessing || strongSelf.processGeneration != generation) {
            return;
        }
        [strongSelf processPendingFileURLs];
    });
}

- (void)scheduleIdleExitAfterDelay:(NSTimeInterval)delay {
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        MyZipHelperDelegate *strongSelf = weakSelf;
        if (strongSelf == nil || strongSelf.didStartProcessing) {
            return;
        }
        if (strongSelf.pendingFileURLs.count > 0) {
            [strongSelf scheduleProcessAfterDelay:0.03];
        } else {
            strongSelf.didStartProcessing = YES;
            [NSApp terminate:nil];
        }
    });
}

- (void)enqueueFileURLs:(NSArray<NSURL *> *)urls {
    BOOL added = NO;
    for (NSURL *url in urls) {
        if (url.isFileURL && url.path.length > 0) {
            [self.pendingFileURLs addObject:url];
            added = YES;
        }
    }
    if (added && self.didFinishLaunching && !self.didStartProcessing) {
        [self scheduleProcessAfterDelay:0.03];
    }
}

#pragma mark - NSApplicationDelegate

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.didFinishLaunching = YES;
    if (self.pendingFileURLs.count > 0) {
        [self scheduleProcessAfterDelay:0.03];
    } else {
        [self scheduleIdleExitAfterDelay:0.30];
    }
}

- (void)application:(NSApplication *)application openURLs:(NSArray<NSURL *> *)urls {
    (void)application;
    [self enqueueFileURLs:urls];
}

- (void)application:(NSApplication *)sender openFiles:(NSArray<NSString *> *)filenames {
    NSMutableArray<NSURL *> *urls = [NSMutableArray arrayWithCapacity:filenames.count];
    for (NSString *path in filenames) {
        if (path.length > 0) {
            [urls addObject:[NSURL fileURLWithPath:path]];
        }
    }
    [self enqueueFileURLs:urls];
    [sender replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
}

@end

NS_ASSUME_NONNULL_END

int main(int argc, const char *argv[]) {
    (void)argc;
    (void)argv;
    @autoreleasepool {
        NSApplication *application = [NSApplication sharedApplication];
        MyZipHelperDelegate *delegate = [[MyZipHelperDelegate alloc] init];
        application.delegate = delegate;
        [application run];
    }
    return 0;
}
