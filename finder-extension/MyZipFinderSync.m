#import <Cocoa/Cocoa.h>
#import <FinderSync/FinderSync.h>

NS_ASSUME_NONNULL_BEGIN

typedef struct {
    __unsafe_unretained NSString *actionId;
    __unsafe_unretained NSString *title;
    __unsafe_unretained NSString *symbolName;
    SEL selector;
} MyZipMenuActionSpec;

@interface MyZipFinderSync : FIFinderSync
@property (nonatomic, copy, nullable) NSArray<NSURL *> *lastMenuURLs;
@end

@implementation MyZipFinderSync

- (instancetype)init {
    self = [super init];
    if (self) {
        [self updateMonitoredDirectories];

        NSNotificationCenter *workspaceCenter = [[NSWorkspace sharedWorkspace] notificationCenter];
        [workspaceCenter addObserver:self
                            selector:@selector(volumesDidChange:)
                                name:NSWorkspaceDidMountNotification
                              object:nil];
        [workspaceCenter addObserver:self
                            selector:@selector(volumesDidChange:)
                                name:NSWorkspaceDidUnmountNotification
                              object:nil];
    }
    return self;
}

- (void)dealloc {
    [[[NSWorkspace sharedWorkspace] notificationCenter] removeObserver:self];
}

#pragma mark - Directory Monitoring

- (void)volumesDidChange:(NSNotification *)notification {
    (void)notification;
    [self updateMonitoredDirectories];
}

- (void)updateMonitoredDirectories {
    NSMutableSet<NSURL *> *directories = [NSMutableSet setWithObject:[NSURL fileURLWithPath:@"/"]];
    NSArray<NSURL *> *mountedVolumes = [[NSFileManager defaultManager]
        mountedVolumeURLsIncludingResourceValuesForKeys:nil
                                                options:NSVolumeEnumerationSkipHiddenVolumes];
    if (mountedVolumes.count > 0) {
        [directories addObjectsFromArray:mountedVolumes];
    }
    [FIFinderSyncController defaultController].directoryURLs = directories;
}

#pragma mark - Shared Configuration

- (NSSet<NSString *> *)defaultEnabledActionIDs {
    static NSSet<NSString *> *defaults = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        defaults = [NSSet setWithArray:@[
            @"compress_dialog",
            @"compress_7z",
            @"compress_zip",
            @"compress_encrypted",
            @"smart_extract",
            @"extract_to_folder",
            @"extract_dialog",
            @"browse_archive",
        ]];
    });
    return defaults;
}

- (nullable NSString *)configFilePath {
    NSArray<NSString *> *paths = NSSearchPathForDirectoriesInDomains(
        NSApplicationSupportDirectory, NSUserDomainMask, YES);
    NSString *appSupportDir = paths.firstObject;
    if (appSupportDir.length == 0) {
        return nil;
    }
    return [appSupportDir stringByAppendingPathComponent:@"MyZip/finder_menu.json"];
}

- (NSSet<NSString *> *)loadEnabledActionIDs {
    NSString *configPath = [self configFilePath];
    if (configPath.length == 0) {
        return [self defaultEnabledActionIDs];
    }

    NSData *data = [NSData dataWithContentsOfFile:configPath];
    if (data.length == 0) {
        return [self defaultEnabledActionIDs];
    }

    NSError *error = nil;
    id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:&error];
    if (error != nil || ![parsed isKindOfClass:[NSDictionary class]]) {
        return [self defaultEnabledActionIDs];
    }

    id enabledValue = ((NSDictionary *)parsed)[@"enabled"];
    if (![enabledValue isKindOfClass:[NSArray class]]) {
        return [self defaultEnabledActionIDs];
    }

    NSMutableSet<NSString *> *enabledSet = [NSMutableSet set];
    for (id entry in (NSArray *)enabledValue) {
        if ([entry isKindOfClass:[NSString class]] && ((NSString *)entry).length > 0) {
            [enabledSet addObject:(NSString *)entry];
        }
    }
    return enabledSet;
}

#pragma mark - Selection & Archive Detection

- (NSSet<NSString *> *)supportedArchiveExtensions {
    static NSSet<NSString *> *extensions = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        extensions = [NSSet setWithArray:@[
            @"zip", @"7z", @"rar", @"tar", @"gz", @"bz2", @"xz",
            @"tgz", @"tbz2", @"txz", @"zst", @"iso", @"dmg",
            @"cab", @"wim", @"arj", @"lzh", @"001",
        ]];
    });
    return extensions;
}

- (BOOL)isArchiveURL:(NSURL *)url {
    if (!url.isFileURL || url.path.length == 0) {
        return NO;
    }

    NSNumber *isDirectory = nil;
    if ([url getResourceValue:&isDirectory forKey:NSURLIsDirectoryKey error:nil] && isDirectory.boolValue) {
        return NO;
    }
    if (url.hasDirectoryPath) {
        return NO;
    }

    NSString *ext = url.pathExtension.lowercaseString;
    if (ext.length == 0) {
        return NO;
    }
    return [[self supportedArchiveExtensions] containsObject:ext];
}

- (NSArray<NSURL *> *)validFileURLsFromArray:(nullable NSArray<NSURL *> *)urls {
    if (urls.count == 0) {
        return @[];
    }
    NSMutableArray<NSURL *> *valid = [NSMutableArray arrayWithCapacity:urls.count];
    for (NSURL *url in urls) {
        if (url.isFileURL && url.path.length > 0) {
            [valid addObject:url];
        }
    }
    return valid;
}

- (nullable NSArray<NSURL *> *)currentSelectedURLs {
    return [FIFinderSyncController defaultController].selectedItemURLs;
}

- (nullable NSURL *)currentTargetedURL {
    return [FIFinderSyncController defaultController].targetedURL;
}

- (NSArray<NSURL *> *)currentTargetURLs {
    NSArray<NSURL *> *selected = [self validFileURLsFromArray:[self currentSelectedURLs]];
    if (selected.count > 0) {
        return selected;
    }
    NSURL *targeted = [self currentTargetedURL];
    if (targeted != nil && targeted.isFileURL && targeted.path.length > 0) {
        return @[targeted];
    }
    return @[];
}

- (NSArray<NSURL *> *)filterArchiveURLs:(NSArray<NSURL *> *)urls {
    NSMutableArray<NSURL *> *archives = [NSMutableArray array];
    for (NSURL *url in urls) {
        if ([self isArchiveURL:url]) {
            [archives addObject:url];
        }
    }
    return archives;
}

- (NSArray<NSURL *> *)targetedCompressURLs {
    NSURL *targeted = [self currentTargetedURL];
    if (targeted == nil || !targeted.isFileURL || targeted.path.length == 0) {
        return @[];
    }

    NSNumber *isDirectory = nil;
    BOOL isDir = ([targeted getResourceValue:&isDirectory forKey:NSURLIsDirectoryKey error:nil] &&
                  isDirectory.boolValue);
    if (!isDir) {
        return @[targeted];
    }

    NSArray<NSURL *> *contents = [[NSFileManager defaultManager]
        contentsOfDirectoryAtURL:targeted
      includingPropertiesForKeys:nil
                         options:NSDirectoryEnumerationSkipsHiddenFiles
                           error:nil];
    NSArray<NSURL *> *children = [self validFileURLsFromArray:contents];
    if (children.count == 0) {
        return @[targeted];
    }
    return [children sortedArrayUsingComparator:^NSComparisonResult(NSURL *a, NSURL *b) {
        return [a.lastPathComponent localizedStandardCompare:b.lastPathComponent];
    }];
}

#pragma mark - Menu & Toolbar Icons

- (nullable NSBundle *)iconResourceBundle {
    return [NSBundle bundleForClass:[self class]];
}

- (nullable NSImage *)loadBundleIconNamed:(NSString *)resourceName size:(NSSize)size {
    NSBundle *bundle = [self iconResourceBundle];
    NSImage *icon = [bundle imageForResource:resourceName];
    if (icon == nil) {
        NSURL *iconURL = [bundle URLForResource:resourceName withExtension:@"png"];
        if (iconURL != nil) {
            icon = [[NSImage alloc] initWithContentsOfURL:iconURL];
        }
    }
    if (icon == nil) {
        return nil;
    }

    NSImage *sized = [icon copy];
    sized.size = size;
    sized.template = NO;
    return sized;
}

- (nullable NSImage *)menuAppIcon {
    return [self loadBundleIconNamed:@"MyZipMenuIcon" size:NSMakeSize(16.0, 16.0)];
}

- (nullable NSImage *)symbolImageNamed:(NSString *)symbolName accessibilityDescription:(NSString *)description {
    if (symbolName.length == 0) {
        return nil;
    }
    NSImage *image = [NSImage imageWithSystemSymbolName:symbolName
                               accessibilityDescription:description];
    image.template = YES;
    return image;
}

#pragma mark - Toolbar Support

- (NSString *)toolbarItemName {
    return @"MyZip";
}

- (NSImage *)toolbarItemImage {
    NSImage *icon = [self loadBundleIconNamed:@"MyZipToolbarIcon" size:NSMakeSize(20.0, 20.0)];
    if (icon != nil) {
        return icon;
    }
    NSImage *fallback = [NSImage imageWithSystemSymbolName:@"archivebox"
                                 accessibilityDescription:@"MyZip"];
    if (fallback != nil) {
        NSImage *sized = [fallback copy];
        sized.size = NSMakeSize(20.0, 20.0);
        sized.template = NO;
        return sized;
    }
    return [[NSImage alloc] initWithSize:NSMakeSize(20.0, 20.0)];
}

- (NSString *)toolbarItemToolTip {
    return @"MyZip 压缩与解压";
}

#pragma mark - FIFinderSync Menu

- (NSMenuItem *)makeMenuItemForSpec:(MyZipMenuActionSpec)spec {
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:spec.title
                                                  action:spec.selector
                                           keyEquivalent:@""];
    item.target = self;
    item.image = [self symbolImageNamed:spec.symbolName accessibilityDescription:spec.title];
    return item;
}

- (NSUInteger)addEnabledCompressItemsToMenu:(NSMenu *)menu enabledIDs:(NSSet<NSString *> *)enabledIDs {
    const MyZipMenuActionSpec compressSpecs[] = {
        { @"compress_dialog",    @"压缩为…",           @"archivebox", @selector(actionCompressDialog:) },
        { @"compress_7z",        @"快速压缩为 .7z",     @"doc.zipper", @selector(actionCompress7z:) },
        { @"compress_zip",       @"快速压缩为 .zip",    @"doc.zipper", @selector(actionCompressZip:) },
        { @"compress_tar_gz",    @"快速压缩为 .tar.gz", @"doc.zipper", @selector(actionCompressTarGz:) },
        { @"compress_encrypted", @"加密压缩…",          @"lock.doc",   @selector(actionCompressEncrypted:) },
    };
    const size_t compressSpecCount = sizeof(compressSpecs) / sizeof(compressSpecs[0]);

    NSUInteger addedCount = 0;
    for (size_t i = 0; i < compressSpecCount; i++) {
        if ([enabledIDs containsObject:compressSpecs[i].actionId]) {
            [menu addItem:[self makeMenuItemForSpec:compressSpecs[i]]];
            addedCount++;
        }
    }
    return addedCount;
}

- (NSUInteger)addEnabledArchiveItemsToMenu:(NSMenu *)menu
                         afterCompressCount:(NSUInteger)compressItemCount
                                enabledIDs:(NSSet<NSString *> *)enabledIDs {
    const MyZipMenuActionSpec archiveSpecs[] = {
        { @"smart_extract",     @"智能解压到当前位置", @"bolt.fill",         @selector(actionSmartExtract:) },
        { @"extract_to_folder", @"解压到同名文件夹",   @"folder.badge.plus", @selector(actionExtractToFolder:) },
        { @"extract_dialog",    @"解压到…",           @"arrow.up.bin",      @selector(actionExtractDialog:) },
        { @"browse_archive",    @"用 MyZip 浏览",     @"eye",               @selector(actionBrowseArchive:) },
        { @"test_archive",      @"测试压缩包完整性",   @"checkmark.shield",  @selector(actionTestArchive:) },
    };
    const size_t archiveSpecCount = sizeof(archiveSpecs) / sizeof(archiveSpecs[0]);

    NSMutableArray<NSMenuItem *> *archiveItems = [NSMutableArray array];
    for (size_t i = 0; i < archiveSpecCount; i++) {
        if ([enabledIDs containsObject:archiveSpecs[i].actionId]) {
            [archiveItems addObject:[self makeMenuItemForSpec:archiveSpecs[i]]];
        }
    }
    if (archiveItems.count == 0) {
        return 0;
    }

    if (compressItemCount > 0) {
        [menu addItem:[NSMenuItem separatorItem]];
    }
    for (NSMenuItem *item in archiveItems) {
        [menu addItem:item];
    }
    return archiveItems.count;
}

- (nullable NSMenu *)menuForToolbarItemWithEnabledIDs:(NSSet<NSString *> *)enabledIDs {
    NSArray<NSURL *> *selectedURLs = [self validFileURLsFromArray:[self currentSelectedURLs]];
    NSArray<NSURL *> *archiveURLs = [self filterArchiveURLs:selectedURLs];
    NSArray<NSURL *> *compressTargets = selectedURLs.count > 0 ? selectedURLs : [self targetedCompressURLs];

    self.lastMenuURLs = compressTargets;

    NSMenu *toolbarMenu = [[NSMenu alloc] initWithTitle:@""];
    NSUInteger compressItemCount = 0;
    if (compressTargets.count > 0) {
        compressItemCount = [self addEnabledCompressItemsToMenu:toolbarMenu enabledIDs:enabledIDs];
    }
    if (archiveURLs.count > 0) {
        [self addEnabledArchiveItemsToMenu:toolbarMenu
                        afterCompressCount:compressItemCount
                               enabledIDs:enabledIDs];
    }
    if (toolbarMenu.numberOfItems == 0) {
        return nil;
    }
    return toolbarMenu;
}

- (nullable NSMenu *)menuForMenuKind:(FIMenuKind)menuKind {
    NSSet<NSString *> *enabledIDs = [self loadEnabledActionIDs];
    if (enabledIDs.count == 0) {
        return nil;
    }

    if (menuKind == FIMenuKindToolbarItemMenu) {
        return [self menuForToolbarItemWithEnabledIDs:enabledIDs];
    }

    if (menuKind != FIMenuKindContextualMenuForItems &&
        menuKind != FIMenuKindContextualMenuForContainer) {
        return nil;
    }

    NSArray<NSURL *> *targetURLs = [self currentTargetURLs];
    if (targetURLs.count == 0) {
        return nil;
    }
    self.lastMenuURLs = targetURLs;

    NSMenu *submenu = [[NSMenu alloc] initWithTitle:@"MyZip"];
    NSUInteger compressItemCount = [self addEnabledCompressItemsToMenu:submenu enabledIDs:enabledIDs];

    NSArray<NSURL *> *archiveURLs = [self filterArchiveURLs:targetURLs];
    if (archiveURLs.count > 0) {
        [self addEnabledArchiveItemsToMenu:submenu
                        afterCompressCount:compressItemCount
                               enabledIDs:enabledIDs];
    }

    if (submenu.numberOfItems == 0) {
        return nil;
    }

    NSMenu *rootMenu = [[NSMenu alloc] initWithTitle:@""];
    NSMenuItem *topItem = [[NSMenuItem alloc] initWithTitle:@"MyZip"
                                                     action:nil
                                              keyEquivalent:@""];
    topItem.image = [self menuAppIcon];
    topItem.submenu = submenu;
    [rootMenu addItem:topItem];
    return rootMenu;
}

#pragma mark - URL Construction & Dispatch

- (NSString *)percentEncodeQueryValue:(NSString *)value {
    static NSCharacterSet *allowedSet = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        NSMutableCharacterSet *set = [NSMutableCharacterSet characterSetWithCharactersInString:
            @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~/"];
        allowedSet = [set copy];
    });
    return [value stringByAddingPercentEncodingWithAllowedCharacters:allowedSet] ?: @"";
}

- (nullable NSURL *)buildDispatchURLForAction:(NSString *)actionId urls:(NSArray<NSURL *> *)urls {
    if (actionId.length == 0 || urls.count == 0) {
        return nil;
    }

    NSURLComponents *components = [[NSURLComponents alloc] init];
    components.scheme = @"myzip";
    components.host = @"finder";

    NSMutableArray<NSString *> *pairs = [NSMutableArray arrayWithCapacity:1 + urls.count];
    [pairs addObject:[NSString stringWithFormat:@"action=%@", [self percentEncodeQueryValue:actionId]]];
    for (NSURL *fileURL in urls) {
        NSString *path = fileURL.path;
        if (path.length > 0) {
            [pairs addObject:[NSString stringWithFormat:@"path=%@", [self percentEncodeQueryValue:path]]];
        }
    }
    if (pairs.count <= 1) {
        return nil;
    }

    components.percentEncodedQuery = [pairs componentsJoinedByString:@"&"];
    return components.URL;
}

- (nullable NSURL *)extensionBundleURL {
    return [NSBundle mainBundle].bundleURL;
}

- (nullable NSURL *)hostApplicationBundleURL {
    NSURL *cursor = [self extensionBundleURL];
    for (NSUInteger depth = 0; depth < 4 && cursor != nil; depth++) {
        cursor = [cursor URLByDeletingLastPathComponent];
        if (cursor == nil) {
            break;
        }
        if ([[cursor pathExtension] caseInsensitiveCompare:@"app"] == NSOrderedSame) {
            return cursor;
        }
    }
    return nil;
}

- (NSWorkspaceOpenConfiguration *)openURLConfiguration {
    NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
    config.activates = NO;
    config.addsToRecentItems = NO;
    return config;
}

- (void)openDispatchURL:(NSURL *)url {
    NSURL *appURL = [self hostApplicationBundleURL];
    if (appURL == nil) {
        appURL = [[NSWorkspace sharedWorkspace] URLForApplicationToOpenURL:url];
    }

    NSWorkspaceOpenConfiguration *config = [self openURLConfiguration];
    if (appURL != nil) {
        [[NSWorkspace sharedWorkspace] openURLs:@[url]
                           withApplicationAtURL:appURL
                                  configuration:config
                              completionHandler:^(NSRunningApplication * _Nullable app, NSError * _Nullable error) {
            (void)app;
            if (error != nil) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    [[NSWorkspace sharedWorkspace] openURL:url];
                });
            }
        }];
    } else {
        [[NSWorkspace sharedWorkspace] openURL:url];
    }
}

- (void)dispatchAction:(NSString *)actionId archiveOnly:(BOOL)archiveOnly {
    NSArray<NSURL *> *targetURLs = self.lastMenuURLs.count > 0 ? self.lastMenuURLs : [self currentTargetURLs];
    if (archiveOnly) {
        targetURLs = [self filterArchiveURLs:targetURLs];
    }
    if (targetURLs.count == 0) {
        return;
    }

    NSURL *launchURL = [self buildDispatchURLForAction:actionId urls:targetURLs];
    if (launchURL != nil) {
        [self openDispatchURL:launchURL];
    }
}

#pragma mark - Action Handlers

- (void)actionCompressDialog:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"compress_dialog" archiveOnly:NO];
}

- (void)actionCompress7z:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"compress_7z" archiveOnly:NO];
}

- (void)actionCompressZip:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"compress_zip" archiveOnly:NO];
}

- (void)actionCompressTarGz:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"compress_tar_gz" archiveOnly:NO];
}

- (void)actionCompressEncrypted:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"compress_encrypted" archiveOnly:NO];
}

- (void)actionSmartExtract:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"smart_extract" archiveOnly:YES];
}

- (void)actionExtractToFolder:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"extract_to_folder" archiveOnly:YES];
}

- (void)actionExtractDialog:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"extract_dialog" archiveOnly:YES];
}

- (void)actionBrowseArchive:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"browse_archive" archiveOnly:YES];
}

- (void)actionTestArchive:(nullable id)sender {
    (void)sender;
    [self dispatchAction:@"test_archive" archiveOnly:YES];
}

@end

NS_ASSUME_NONNULL_END
