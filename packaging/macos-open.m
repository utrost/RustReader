#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

extern void rustreader_open_file(const char *path);

@interface RustReaderOpenDocuments : NSObject
@end

@implementation RustReaderOpenDocuments
- (void)openURL:(NSAppleEventDescriptor *)event withReply:(NSAppleEventDescriptor *)reply {
    NSString *link = [event paramDescriptorForKeyword:keyDirectObject].stringValue;
    if ([link hasPrefix:@"rustreader://"]) {
        rustreader_open_file(link.UTF8String);
    }
}
- (void)openDocuments:(NSAppleEventDescriptor *)event
            withReply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *items = [event paramDescriptorForKeyword:keyDirectObject];
    for (NSInteger i = 1; i <= items.numberOfItems; i++) {
        NSAppleEventDescriptor *item = [items descriptorAtIndex:i];
        NSURL *url = [item coerceToDescriptorType:typeFileURL].fileURLValue;
        if (url.isFileURL && url.fileSystemRepresentation) {
            rustreader_open_file(url.fileSystemRepresentation);
        }
    }
}
@end

void rustreader_listen_for_documents(void) {
    // AppKit sets up its default handlers during launch. Preserve winit's
    // application delegate and replace just the Open Documents event.
    static RustReaderOpenDocuments *handler;
    handler = [RustReaderOpenDocuments new];
    [[NSNotificationCenter defaultCenter]
        addObserverForName:NSApplicationWillFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(NSNotification *notification) {
            [[NSAppleEventManager sharedAppleEventManager]
                setEventHandler:handler andSelector:@selector(openDocuments:withReply:)
                forEventClass:kCoreEventClass andEventID:kAEOpenDocuments];
            [[NSAppleEventManager sharedAppleEventManager]
                setEventHandler:handler andSelector:@selector(openURL:withReply:)
                forEventClass:kInternetEventClass andEventID:kAEGetURL];
        }];
}
