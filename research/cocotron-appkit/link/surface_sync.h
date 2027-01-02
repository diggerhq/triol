// Local, process-wide GPU clients. Callers serialize changes and take a
// snapshot before calling out so callbacks never run under the registry lock.
struct listeners {
    _IOSurfaceGPUCallbacks items[4];
    unsigned count;
};

static void subscribe(struct listeners *list, const _IOSurfaceGPUCallbacks *entry) {
    if (!entry || (entry->version != 1 && entry->version != 2)) return;
    for (unsigned i = 0; i < list->count; ++i)
        if (list->items[i].writeback == entry->writeback &&
            list->items[i].forget == entry->forget) return;
    if (list->count == sizeof(list->items) / sizeof(list->items[0])) return;
    // The v1 record ends before finish.
    list->items[list->count++] = (_IOSurfaceGPUCallbacks){
        .version = entry->version, .writeback = entry->writeback, .forget = entry->forget,
        .finish = entry->version == 2 ? entry->finish : NULL
    };
}

static void synchronize_copies(const struct listeners *list, IOSurfaceRef surface, int avoid) {
    for (unsigned i = 0; i < list->count; ++i) {
        const _IOSurfaceGPUCallbacks *item = &list->items[i];
        void (*sync)(IOSurfaceRef) = avoid && item->version == 2 ? item->finish : item->writeback;
        if (sync) sync(surface);
    }
}

static void forget_copies(const struct listeners *list, IOSurfaceRef surface) {
    for (unsigned i = 0; i < list->count; ++i)
        if (list->items[i].forget) list->items[i].forget(surface);
}
