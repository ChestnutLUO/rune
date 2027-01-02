// Tells Rune what other apps play, as lines of JSON on the standard output.
//
// macOS gives this only through MediaRemote, a private framework, and since macOS 15.4 only to
// Apple's own programs. So Rune lets the system's Perl load this library and call
// `rune_now_playing_run`. Nothing else of Rune links to MediaRemote, and the build for the App
// Store leaves this library out (see build.sh): without it, Rune offers no other apps.
//
// The system names one app that is "now playing", and keeps naming it when it pauses while
// another plays on. So each app is asked by itself here.
//
// How MediaRemote is called through Perl, and the signatures of its functions, come from
// mediaremote-adapter, whose licence is in assets/licenses/mediaremote-adapter-LICENSE.txt.

#import <AppKit/AppKit.h>
#import <CommonCrypto/CommonDigest.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <stdio.h>
#import <unistd.h>

// How often the apps are asked. Their notifications are not used, as they are only certain to
// come for the app that the system names.
static const useconds_t kPollMicroseconds = 400 * 1000;
static const int64_t kAnswerNanoseconds = 2 * NSEC_PER_SEC;
// How many times in a row the system may leave the question which apps there are unanswered.
static const int kUnansweredLimit = 5;
// A cover may come after the title, or the one before it may still be given at first.
static const int kArtworkTries = 12;
static const NSUInteger kArtworkInputLimit = 32 * 1024 * 1024;
static const int kArtworkPixels = 480;
static const NSUInteger kTextLimit = 512;
static const unsigned int kPlaying = 1;

typedef void (*GetClients)(dispatch_queue_t, void (^)(NSArray *));
typedef CFStringRef (*ClientText)(id);
typedef int (*ClientPid)(id);
typedef id (*GetLocalOrigin)(void);
typedef CFTypeRef (*CreatePlayerPath)(id origin, id client, id player);
typedef void (*GetPlaybackState)(id path, dispatch_queue_t, void (^)(unsigned int));
typedef void (*GetInfo)(id path, bool artwork, dispatch_queue_t, void (^)(NSDictionary *, id));

static GetClients getClients;
static ClientText clientBundle;
static ClientPid clientPid;
static GetLocalOrigin getLocalOrigin;
static CreatePlayerPath createPlayerPath;
static GetPlaybackState getPlaybackState;
static GetInfo getInfo;
static dispatch_queue_t answers;
// Rune itself, which started this process. What it plays, it knows better.
static pid_t runePid;
static NSString *runeBundle;

// What is remembered of an app while it is there.
@interface RuneApp : NSObject
@property(nonatomic, copy) NSString *track;
@property(nonatomic) int artworkTries;
@property(nonatomic, copy) NSString *artworkId;
@property(nonatomic, copy) NSString *name;
@end
@implementation RuneApp
@end

static bool load(void) {
  CFURLRef url = CFURLCreateWithFileSystemPath(
      kCFAllocatorDefault, CFSTR("/System/Library/PrivateFrameworks/MediaRemote.framework"),
      kCFURLPOSIXPathStyle, true);
  CFBundleRef bundle = url ? CFBundleCreate(kCFAllocatorDefault, url) : NULL;
  if (url) CFRelease(url);
  if (!bundle) return false;
#define FIND(variable, type, name) \
  variable = (type)CFBundleGetFunctionPointerForName(bundle, CFSTR(name))
  FIND(getClients, GetClients, "MRMediaRemoteGetNowPlayingClients");
  FIND(clientBundle, ClientText, "MRNowPlayingClientGetBundleIdentifier");
  FIND(clientPid, ClientPid, "MRNowPlayingClientGetProcessIdentifier");
  FIND(getLocalOrigin, GetLocalOrigin, "MRMediaRemoteGetLocalOrigin");
  FIND(createPlayerPath, CreatePlayerPath, "MRNowPlayingPlayerPathCreate");
  FIND(getPlaybackState, GetPlaybackState, "MRMediaRemoteGetPlaybackStateForPlayer");
  FIND(getInfo, GetInfo, "MRMediaRemoteGetNowPlayingInfoForPlayer");
#undef FIND
  // The bundle stays loaded, as its functions are used until the end.
  return getClients && clientBundle && clientPid && getLocalOrigin && createPlayerPath &&
         getPlaybackState && getInfo;
}

// Asks and waits for the answer. Nil when none came in time. What comes later is dropped.
static id ask(void (^question)(void (^answer)(id))) {
  dispatch_semaphore_t done = dispatch_semaphore_create(0);
  __block id result = nil;
  __block bool late = false;
  NSObject *guard = [NSObject new];
  question(^(id answer) {
    @synchronized(guard) {
      if (!late) result = answer;
    }
    dispatch_semaphore_signal(done);
  });
  dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, kAnswerNanoseconds));
  @synchronized(guard) {
    late = true;
    return result;
  }
}

static NSString *text(id value) {
  if (![value isKindOfClass:NSString.class] || [value length] == 0) return nil;
  NSString *string = value;
  if (string.length <= kTextLimit) return string;
  NSRange last = [string rangeOfComposedCharacterSequenceAtIndex:kTextLimit];
  return [string substringToIndex:last.location];
}

static NSNumber *number(id value) {
  if (![value isKindOfClass:NSNumber.class] || !isfinite([value doubleValue])) return nil;
  return value;
}

static NSString *parentBundle(id client, NSString *bundle) {
  SEL parent = NSSelectorFromString(@"parentApplicationBundleIdentifier");
  if ([client respondsToSelector:parent]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Warc-performSelector-leaks"
    NSString *found = text([client performSelector:parent]);
#pragma clang diagnostic pop
    if (found) return found;
  }
  return bundle;
}

static NSString *appName(id client, NSString *bundle, pid_t pid) {
  NSRunningApplication *app =
      bundle ? [NSRunningApplication runningApplicationsWithBundleIdentifier:bundle].firstObject
             : nil;
  if (!app) app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
  NSString *name = text(app.localizedName);
  if (name) return name;
  SEL shown = NSSelectorFromString(@"displayName");
  if (![client respondsToSelector:shown]) return nil;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Warc-performSelector-leaks"
  return text([client performSelector:shown]);
#pragma clang diagnostic pop
}

static void emit(NSDictionary *line) {
  NSData *data = [NSJSONSerialization dataWithJSONObject:line options:0 error:nil];
  if (!data) return;
  if (fwrite(data.bytes, 1, data.length, stdout) != data.length || fputc('\n', stdout) == EOF ||
      fflush(stdout) != 0) {
    _exit(0);
  }
}

// The cover, small enough to be sent and shown, or nil if it is no image.
static NSData *smaller(NSData *data) {
  if (data.length == 0 || data.length > kArtworkInputLimit) return nil;
  CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
  if (!source) return nil;
  NSDictionary *options = @{
    (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
    (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
    (id)kCGImageSourceThumbnailMaxPixelSize : @(kArtworkPixels),
  };
  CGImageRef image =
      CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
  CFRelease(source);
  if (!image) return nil;
  NSMutableData *jpeg = [NSMutableData data];
  CGImageDestinationRef destination = CGImageDestinationCreateWithData(
      (__bridge CFMutableDataRef)jpeg, CFSTR("public.jpeg"), 1, NULL);
  bool written = false;
  if (destination) {
    CGImageDestinationAddImage(
        destination, image,
        (__bridge CFDictionaryRef)
            @{(id)kCGImageDestinationLossyCompressionQuality : @0.85});
    written = CGImageDestinationFinalize(destination);
    CFRelease(destination);
  }
  CGImageRelease(image);
  return written ? jpeg : nil;
}

static NSString *digest(NSData *data) {
  unsigned char bytes[CC_SHA256_DIGEST_LENGTH];
  CC_SHA256(data.bytes, (CC_LONG)data.length, bytes);
  NSMutableString *hex = [NSMutableString string];
  for (int i = 0; i < 16; i++) [hex appendFormat:@"%02x", bytes[i]];
  return hex;
}

static void findArtwork(RuneApp *app, id path) {
  if (app.artworkTries <= 0) return;
  app.artworkTries--;
  NSData *data = ask(^(void (^answer)(id)) {
    getInfo(path, true, answers, ^(NSDictionary *info, id image) {
      id found = info[@"kMRMediaRemoteNowPlayingInfoArtworkData"];
      SEL bytes = NSSelectorFromString(@"imageData");
      if (!found && [image respondsToSelector:bytes]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Warc-performSelector-leaks"
        found = [image performSelector:bytes];
#pragma clang diagnostic pop
      }
      answer([found isKindOfClass:NSData.class] ? found : nil);
    });
  });
  if (data.length == 0 || data.length > kArtworkInputLimit) return;
  NSString *identifier = digest(data);
  if ([identifier isEqualToString:app.artworkId]) return;
  NSData *jpeg = smaller(data);
  if (!jpeg) return;
  app.artworkId = identifier;
  emit(@{
    @"artwork" : @{@"id" : identifier, @"data" : [jpeg base64EncodedStringWithOptions:0]}
  });
}

// What an app plays, or nil if it has not played since it is known.
static NSDictionary *describe(id client, id origin, NSMutableDictionary *known,
                              NSMutableSet *present) {
  pid_t pid = clientPid(client);
  if (pid <= 0 || pid == runePid) return nil;
  NSString *bundle = text((__bridge NSString *)clientBundle(client));
  id path = CFBridgingRelease(createPlayerPath(origin, client, nil));
  if (!path) return nil;
  NSString *key = [NSString stringWithFormat:@"%d %@", pid, bundle ?: @""];
  RuneApp *app = known[key];
  if (app) [present addObject:key];
  NSNumber *state = ask(^(void (^answer)(id)) {
    getPlaybackState(path, answers, ^(unsigned int value) { answer(@(value)); });
  });
  bool playing = state.unsignedIntValue == kPlaying;
  if (!app && !playing) return nil;
  NSString *parent = parentBundle(client, bundle);
  // The system may play for Rune in a process of its own.
  if (runeBundle && ([parent isEqualToString:runeBundle] || [bundle isEqualToString:runeBundle])) {
    return nil;
  }
  if (!app) {
    app = [RuneApp new];
    app.name = appName(client, parent, pid);
    known[key] = app;
    [present addObject:key];
  }
  NSDictionary *info = ask(^(void (^answer)(id)) {
    getInfo(path, false, answers, ^(NSDictionary *value, id image) { answer(value); });
  });
  if (![info isKindOfClass:NSDictionary.class]) info = @{};
  NSString *title = text(info[@"kMRMediaRemoteNowPlayingInfoTitle"]);
  NSString *artist = text(info[@"kMRMediaRemoteNowPlayingInfoArtist"]);
  NSString *album = text(info[@"kMRMediaRemoteNowPlayingInfoAlbum"]);
  NSString *track =
      [NSString stringWithFormat:@"%@\n%@\n%@", title ?: @"", artist ?: @"", album ?: @""];
  if (![track isEqualToString:app.track]) {
    app.track = track;
    app.artworkId = nil;
    app.artworkTries = kArtworkTries;
  }
  // Only for the app that plays: a cover that nobody sees is not worth the work.
  if (playing) findArtwork(app, path);

  NSMutableDictionary *result = [NSMutableDictionary dictionary];
  result[@"pid"] = @(pid);
  result[@"bundle"] = bundle;
  result[@"parent"] = parent;
  result[@"name"] = app.name;
  result[@"playing"] = @(playing);
  result[@"title"] = title;
  result[@"artist"] = artist;
  result[@"album"] = album;
  result[@"duration"] = number(info[@"kMRMediaRemoteNowPlayingInfoDuration"]);
  result[@"elapsed"] = number(info[@"kMRMediaRemoteNowPlayingInfoElapsedTime"]);
  result[@"rate"] = number(info[@"kMRMediaRemoteNowPlayingInfoPlaybackRate"]);
  id at = info[@"kMRMediaRemoteNowPlayingInfoTimestamp"];
  if ([at isKindOfClass:NSDate.class]) result[@"at"] = @([at timeIntervalSince1970]);
  result[@"artwork"] = app.artworkId;
  return result;
}

// Ends the process once Rune is gone: its end of the pipe closes even when it crashes.
static void endWithRune(void) {
  [NSThread detachNewThreadWithBlock:^{
    char bytes[64];
    ssize_t count;
    do {
      count = read(STDIN_FILENO, bytes, sizeof(bytes));
    } while (count > 0 || (count < 0 && errno == EINTR));
    _exit(0);
  }];
}

__attribute__((visibility("default"))) void rune_now_playing_run(void) {
  runePid = getppid();
  endWithRune();
  @autoreleasepool {
    if (!load()) {
      fputs("MediaRemote does not have what is needed\n", stderr);
      _exit(2);
    }
    runeBundle =
        [NSRunningApplication runningApplicationWithProcessIdentifier:runePid].bundleIdentifier;
    answers = dispatch_queue_create("rune.now-playing", DISPATCH_QUEUE_SERIAL);
  }
  NSMutableDictionary<NSString *, RuneApp *> *known = [NSMutableDictionary dictionary];
  NSArray *last = nil;
  int unanswered = 0;
  while (true) {
    @autoreleasepool {
      NSArray *clients = ask(^(void (^answer)(id)) {
        getClients(answers, ^(NSArray *found) { answer(found ?: @[]); });
      });
      if (!clients) {
        if (++unanswered >= kUnansweredLimit) {
          fputs("MediaRemote does not answer\n", stderr);
          _exit(3);
        }
      } else {
        unanswered = 0;
        id origin = getLocalOrigin();
        NSMutableArray *apps = [NSMutableArray array];
        NSMutableSet *present = [NSMutableSet set];
        for (id client in clients) {
          NSDictionary *app = describe(client, origin, known, present);
          if (app) [apps addObject:app];
        }
        for (NSString *key in known.allKeys) {
          if (![present containsObject:key]) [known removeObjectForKey:key];
        }
        if (![apps isEqualToArray:last]) {
          last = apps;
          emit(@{@"apps" : apps});
        }
      }
    }
    usleep(kPollMicroseconds);
  }
}
