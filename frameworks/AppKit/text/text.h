// SPDX-License-Identifier: Apache-2.0
#ifndef TIROL_U04_TEXT_H
#define TIROL_U04_TEXT_H
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <uchar.h>

enum { TX_LIMIT = 2048, TX_HISTORY = 16 };
typedef struct { size_t start, length; } TxRange;
typedef struct { const char16_t *data; size_t length; } TxString;
typedef struct {
    char16_t data[TX_LIMIT];
    size_t length;
    TxRange selection;
} TxStorage;

// Caller owns the editor. Initialize with tx_begin before use. Treat fields
// as read-only. A single UI thread owns edits and layout.
typedef struct {
    TxStorage storage, before_mark, history[TX_HISTORY];
    size_t depth;
    bool typing, field, composing;
    TxRange mark;
    uint64_t revision;
} TxView;

bool tx_begin(TxView *, TxString initial, bool field);
bool tx_select(TxView *, TxRange);
void tx_break_typing(TxView *);
bool tx_insert(TxView *, TxString); // empty string deletes selection
bool tx_mark(TxView *, TxString, TxRange relative_selection);
void tx_unmark(TxView *, bool commit);
bool tx_undo(TxView *);
bool tx_find_next(TxView *, TxString needle, bool wrap);

// Advance in caller-defined fixed-point units. Zero is valid. No reentry.
typedef uint32_t (*TxAdvance)(void *font, uint32_t scalar);
typedef struct { uint32_t width; TxAdvance advance; void *font; } TxContainer;
typedef struct {
    TxRange characters; // includes terminating LF, if any
    uint32_t width;
} TxFragment;
typedef struct {
    const TxView *owner;
    uint64_t revision;
    size_t count;
    TxFragment lines[TX_LIMIT + 1];
} TxLayout;

bool tx_layout(const TxView *, TxContainer, TxLayout *);
const TxFragment *tx_fragment(const TxView *, const TxLayout *, size_t offset);
typedef void (*TxTrap)(const char *record);
_Noreturn void tx_unsupported(uint64_t launch, TxTrap);
#endif
