// SPDX-License-Identifier: Apache-2.0
// Private AppKit state. Caller serializes all operations on the class lock.
// Each PID starts with a provisional lifetime on either import or registration.
// Last unregister detaches that lifetime even if no proxy has read an attribute.
#pragma once
#import <Foundation/Foundation.h>

static NSCountedSet *registrations;
static NSCountedSet *imports;
static NSMutableDictionary *lifetimes;

static id currentLifetime(NSNumber *key) {
    if (!lifetimes) lifetimes = [NSMutableDictionary new];
    id lifetime = [lifetimes objectForKey:key];
    if (!lifetime) {
        lifetime = [[[NSObject alloc] init] autorelease];
        [lifetimes setObject:lifetime forKey:key];
    }
    return lifetime;
}

static id importLifetime(pid_t pid) {
    if (!imports) imports = [NSCountedSet new];
    id lifetime = currentLifetime([NSNumber numberWithInt:pid]);
    [imports addObject:lifetime];
    return [lifetime retain];
}

static BOOL lifetimeValid(pid_t pid, id lifetime) {
    return lifetime && lifetime == [lifetimes objectForKey:[NSNumber numberWithInt:pid]];
}

static void releaseLifetime(pid_t pid, id lifetime) {
    if (!lifetime) return;
    [imports removeObject:lifetime];
    NSNumber *key = [NSNumber numberWithInt:pid];
    if (![imports countForObject:lifetime] && ![registrations countForObject:key] &&
        [lifetimes objectForKey:key] == lifetime)
        [lifetimes removeObjectForKey:key];
    [lifetime release];
}

static void registerProcess(pid_t pid) {
    if (pid <= 0) return;
    if (!registrations) registrations = [NSCountedSet new];
    NSNumber *key = [NSNumber numberWithInt:pid];
    currentLifetime(key);
    [registrations addObject:key];
}

static void unregisterProcess(pid_t pid) {
    NSNumber *key = [NSNumber numberWithInt:pid];
    if (![registrations countForObject:key]) return;
    [registrations removeObject:key];
    if (![registrations countForObject:key]) [lifetimes removeObjectForKey:key];
}
