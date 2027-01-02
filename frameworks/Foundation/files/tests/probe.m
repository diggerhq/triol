// For a future approved reference capture only. Run in a disposable profile.
#import <Foundation/Foundation.h>
#include <stdio.h>

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc < 2) return 2;
        NSBundle *bundle = [NSBundle bundleWithPath:[NSString stringWithUTF8String:argv[1]]];
        if (![bundle.bundleIdentifier isEqualToString:@"org.tirol.N04"]) return 3;
        NSURL *url = [bundle URLForResource:@"hello" withExtension:@"txt"];
        if (!url) return 4;
        NSString *text = [NSString stringWithContentsOfURL:url
                              encoding:NSUTF8StringEncoding error:NULL];
        if (!text) return 5;
        NSUserDefaults *writer = [[NSUserDefaults alloc] initWithSuiteName:bundle.bundleIdentifier];
        [writer setObject:text forKey:@"message"];
        if (![writer synchronize]) return 6;
        NSUserDefaults *reader = [[NSUserDefaults alloc] initWithSuiteName:bundle.bundleIdentifier];
        NSString *saved = [reader stringForKey:@"message"];
        if (![text isEqualToString:saved]) return 7;
        puts(saved.UTF8String);
        return 0;
    }
}
