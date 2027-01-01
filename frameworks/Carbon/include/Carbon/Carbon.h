/* Tirol Carbon/HIToolbox subset (U18). Original declarations written from
 * public interface facts for the E04-ranked symbols only. Not an Apple
 * header: only the names, types and values an app binary depends on. */
#ifndef TIROL_CARBON_H
#define TIROL_CARBON_H

#include <stdint.h>
#include "tirol_cf.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef int32_t OSStatus;
typedef uint32_t OSType;
typedef uint32_t OptionBits;
typedef uint32_t EventParamName;
typedef uint32_t EventParamType;
typedef uint32_t ByteCount;
typedef uint32_t UInt32;
typedef uint16_t UInt16;
typedef uint8_t UInt8;
typedef unsigned char Boolean;

typedef struct OpaqueEventRef *EventRef;
typedef struct OpaqueEventTargetRef *EventTargetRef;
typedef struct OpaqueEventHandlerRef *EventHandlerRef;
typedef struct OpaqueEventHandlerCallRef *EventHandlerCallRef;
typedef struct OpaqueEventHotKeyRef *EventHotKeyRef;
typedef OSStatus (*EventHandlerProcPtr)(EventHandlerCallRef call, EventRef event, void *userData);
typedef EventHandlerProcPtr EventHandlerUPP;
#define NewEventHandlerUPP(p) ((EventHandlerUPP)(p))
#define DisposeEventHandlerUPP(p) ((void)(p))

typedef struct { OSType signature; UInt32 id; } EventHotKeyID;
typedef struct { OSType eventClass; UInt32 eventKind; } EventTypeSpec;

#define TIROL_FOURCC(a, b, c, d) \
    (((UInt32)(a) << 24) | ((UInt32)(b) << 16) | ((UInt32)(c) << 8) | (UInt32)(d))

enum {
    noErr = 0,
    paramErr = -50,
    unimpErr = -4,
    eventInternalErr = -9868,
    eventParameterNotFoundErr = -9870,
    eventNotHandledErr = -9874,
    eventHotKeyExistsErr = -9878,
    eventHotKeyInvalidErr = -9879,
};

enum {
    kEventClassKeyboard = TIROL_FOURCC('k', 'e', 'y', 'b'),
    kEventHotKeyPressed = 5,
    kEventHotKeyReleased = 6,
    kEventParamDirectObject = TIROL_FOURCC('-', '-', '-', '-'),
    typeEventHotKeyID = TIROL_FOURCC('h', 'k', 'i', 'd'),
};

/* Carbon modifier bits (Events.h era values). */
enum {
    cmdKey = 1 << 8,
    shiftKey = 1 << 9,
    alphaLock = 1 << 10,
    optionKey = 1 << 11,
    controlKey = 1 << 12,
};

/* Event targets and handlers. */
EventTargetRef GetApplicationEventTarget(void);
EventTargetRef GetEventDispatcherTarget(void);
OSStatus InstallEventHandler(EventTargetRef target, EventHandlerUPP handler, UInt32 numTypes,
                             const EventTypeSpec *list, void *userData, EventHandlerRef *outRef);
OSStatus RemoveEventHandler(EventHandlerRef ref);
OSStatus AddEventTypesToHandler(EventHandlerRef ref, UInt32 numTypes, const EventTypeSpec *list);
OSStatus RemoveEventTypesFromHandler(EventHandlerRef ref, UInt32 numTypes, const EventTypeSpec *list);

/* Events. */
OSType GetEventClass(EventRef event);
UInt32 GetEventKind(EventRef event);
OSStatus GetEventParameter(EventRef event, EventParamName name, EventParamType desiredType,
                           EventParamType *outActualType, ByteCount bufferSize,
                           ByteCount *outActualSize, void *outData);

/* Hot keys. */
OSStatus RegisterEventHotKey(UInt32 keyCode, UInt32 modifiers, EventHotKeyID id,
                             EventTargetRef target, OptionBits options, EventHotKeyRef *outRef);
OSStatus UnregisterEventHotKey(EventHotKeyRef ref);

/* Keyboard state. */
UInt32 GetCurrentKeyModifiers(void);
Boolean IsSecureEventInputEnabled(void);
OSStatus EnableSecureEventInput(void);
OSStatus DisableSecureEventInput(void);
UInt8 LMGetKbdType(void);

/* Ranked but not implemented in this slice: each traps as
 * T0 UNSUPPORTED <launch> <lower-case symbol> and fails cleanly. */
OSStatus CopySymbolicHotKeys(CFArrayRef *outArray);
OSStatus PushSymbolicHotKeyMode(OptionBits options, void **outToken);
void PopSymbolicHotKeyMode(void *token);

/* Text Input Sources. The kTIS* keys are data symbols holding CFStrings
 * created at load (apps bind the symbol and load the pointer), so they are
 * not const here. */
typedef CFTypeRef TISInputSourceRef;

TISInputSourceRef TISCopyCurrentKeyboardInputSource(void);
TISInputSourceRef TISCopyCurrentKeyboardLayoutInputSource(void);
TISInputSourceRef TISCopyCurrentASCIICapableKeyboardInputSource(void);
TISInputSourceRef TISCopyCurrentASCIICapableKeyboardLayoutInputSource(void);
TISInputSourceRef TISCopyInputSourceForLanguage(CFStringRef language);
CFArrayRef TISCreateInputSourceList(CFDictionaryRef properties, Boolean includeAllInstalled);
OSStatus TISSelectInputSource(TISInputSourceRef source);
void *TISGetInputSourceProperty(TISInputSourceRef source, CFStringRef key);

extern CFStringRef kTISPropertyInputSourceID;
extern CFStringRef kTISPropertyLocalizedName;
extern CFStringRef kTISPropertyInputSourceCategory;
extern CFStringRef kTISPropertyInputSourceType;
extern CFStringRef kTISPropertyInputModeID;
extern CFStringRef kTISPropertyInputSourceIsASCIICapable;
extern CFStringRef kTISPropertyInputSourceIsEnableCapable;
extern CFStringRef kTISPropertyInputSourceIsSelectCapable;
extern CFStringRef kTISPropertyInputSourceIsEnabled;
extern CFStringRef kTISPropertyInputSourceIsSelected;
extern CFStringRef kTISPropertyUnicodeKeyLayoutData;
extern CFStringRef kTISPropertyIconRef;
extern CFStringRef kTISCategoryKeyboardInputSource;
extern CFStringRef kTISTypeKeyboardLayout;
extern CFStringRef kTISTypeKeyboardInputMode;
extern CFStringRef kTISNotifySelectedKeyboardInputSourceChanged;
extern CFStringRef kTISNotifyEnabledKeyboardInputSourcesChanged;

#ifdef __cplusplus
}
#endif
#endif
