// SPDX-License-Identifier: Apache-2.0
// Freestanding Darwin arm64 subset. See README for interface sources.
typedef unsigned U32;
typedef struct { U32 selector, scope, element; } Address;
typedef void (^Listener)(U32, const Address *);
_Static_assert(sizeof(Address) == 12 && sizeof(int) == 4, "Darwin property ABI");

unsigned char AudioObjectHasProperty(U32, const Address *);
int AudioObjectGetPropertyDataSize(U32, const Address *, U32, const void *, U32 *);
int AudioObjectGetPropertyData(U32, const Address *, U32, const void *, U32 *, void *);
int AudioObjectSetPropertyData(U32, const Address *, U32, const void *, U32, const void *);
int AudioObjectAddPropertyListenerBlock(U32, const Address *, void *, Listener);
int AudioObjectRemovePropertyListenerBlock(U32, const Address *, void *, Listener);

int _AXGetClientForCurrentRequestUntrusted(void);
void _AXSetClientIdentificationOverride(int);
_Bool _AXUIElementRequestServicedBySecondaryAXThread(void);
int _AXUIElementUseSecondaryAXThread(_Bool);
