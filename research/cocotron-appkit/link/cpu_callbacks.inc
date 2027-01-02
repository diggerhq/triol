- (void)addPresentedHandler:(MTLDrawablePresentedHandler)handler {
    @synchronized(self) {
        if (handler && !_claimed) [_handlers addObject:[[handler copy] autorelease]];
    }
}

- (void)_tirolPresentAfterCompletion:(BOOL)success {
    NSArray *callbacks;
    @synchronized(self) {
        if (_claimed) return;
        _claimed = YES;
        callbacks = _handlers;
        _handlers = nil;
    }
    // Transfer ownership out of the lock. A dropped frame still completes
    // the request, with the presentation timestamp left at zero.
    [self retain];
    @try {
        if (success) [self publishSnapshot];
        for (MTLDrawablePresentedHandler handler in callbacks) handler(self);
    } @finally {
        [callbacks release];
        [self release];
    }
}
