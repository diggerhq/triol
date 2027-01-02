// Isolated main-thread process with exclusive ownership of its custom events.
#include <HIToolbox/CarbonEventsCore.h>

int main(void) {
    EventQueueRef q = GetMainEventQueue();
    if (!q || GetCurrentEventQueue() != q) return 41;
    const ItemCount base = GetNumEventsInQueue(q);
    // Same kind in two classes, two different kinds of the same class.
    // A final standard priority event tests FIFO within that priority.
    const EventTypeSpec types[] = {{'tirq', 4}, {'tirs', 4}, {'tirq', 5}, {'tirq', 6}};
    const EventPriority priority[] = {kEventPriorityStandard, kEventPriorityLow,
                                      kEventPriorityHigh, kEventPriorityStandard};
    EventRef events[4];
    for (unsigned i = 0; i < 4; ++i) {
        EventRef e = NULL;
        if (CreateEvent(NULL, types[i].eventClass, types[i].eventKind, 1.0,
                        kEventAttributeNone, &e) || !e) return 42;
        if (GetEventClass(e) != types[i].eventClass || GetEventKind(e) != types[i].eventKind ||
            GetEventRetainCount(e) != 1) return 43;
        if (RetainEvent(e) != e || GetEventRetainCount(e) != 2) return 44;
        ReleaseEvent(e);
        if (PostEventToQueue(q, e, priority[i]) || !IsEventInQueue(q, e) ||
            GetEventRetainCount(e) != 2) return 45;
        if (PostEventToQueue(q, e, kEventPriorityHigh) != eventAlreadyPostedErr ||
            GetEventRetainCount(e) != 2) return 46;
        events[i] = e;
        ReleaseEvent(e); // only the queue owns it
    }
    EventTypeSpec miss = {'tirs', 5};
    if (GetNumEventsInQueue(q) != base + 4 ||
        AcquireFirstMatchingEventInQueue(q, 1, &miss, 0)) return 47;
    EventRef match = AcquireFirstMatchingEventInQueue(q, 1, &types[1], 0);
    if (match != events[1] || GetEventRetainCount(match) != 2 ||
        !IsEventInQueue(q, match)) return 48;
    ReleaseEvent(match);
    const unsigned order[] = {2, 0, 3, 1};
    for (unsigned i = 0; i < 4; ++i) {
        EventRef e = AcquireFirstMatchingEventInQueue(q, 4, types, 0);
        if (e != events[order[i]] || GetEventRetainCount(e) != 2) return 49;
        if (RemoveEventFromQueue(q, e) || IsEventInQueue(q, e) ||
            GetEventRetainCount(e) != 1) return 50;
        if (RemoveEventFromQueue(q, e) != eventNotInQueueErr) return 51;
        ReleaseEvent(e);
    }
    if (GetNumEventsInQueue(q) != base ||
        AcquireFirstMatchingEventInQueue(q, 4, types, 0)) return 52;
    return 37;
}
