#import <Foundation/Foundation.h>
#include <assert.h>
#include <unistd.h>
typedef int audit_token_t;
typedef int OSStatus;
enum { procNotFound=-600, paramErr=-50, kLSApplicationNotFoundErr=-10814 };
#define NSDebugDescriptionErrorKey @"NSDebugDescription"
#define PROC_PIDPATHINFO_MAXSIZE 4096
#define audit_token_to_pid(token) (token)
static const char *path;
static int proc_pidpath(int pid, char *buffer, size_t size)
{
    if (pid != getpid() || strlen(path) >= size)
        return 0;
    strcpy(buffer, path);
    return strlen(path);
}
#include "proxy.inc"

int main(int argc, char **argv)
{
    @autoreleasepool {
        NSError *error = nil;
        assert(![LSBundleProxy bundleProxyWithAuditToken:0 error:&error]);
        assert([error code] == procNotFound);
        path = argv[0];
        assert(![LSBundleProxy bundleProxyWithAuditToken:getpid() error:&error]);
        assert([error code] == paramErr);
        path = argv[1];
        error = nil;
        LSBundleProxy *proxy = [LSBundleProxy bundleProxyWithAuditToken:getpid() error:&error];
        assert(!error && [[proxy bundleIdentifier] isEqual:@"org.example.browser"]);
        assert([[proxy localizedName] isEqual:@"Browser"]);
        puts("bundle attribution and rejection passed");
    }
}
