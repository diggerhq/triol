// SPDX-License-Identifier: Apache-2.0
// Swift small strings store UTF-8 bytes in increasing address order.
// 0xe1 marks one ASCII byte, 0xa3 three non-ASCII bytes.
.text
.p2align 2
.macro key name, bytes, tag=0xe100
.globl _$s7SwiftUI13KeyEquivalentV\name\()ACvgZ
_$s7SwiftUI13KeyEquivalentV\name\()ACvgZ:
    mov x9, #(\bytes & 0xffff)
    movk x9, #(\bytes >> 16), lsl #16
    movz x10, #\tag, lsl #48
    stp x9, x10, [x8]
    ret
.endm

key 3tab, 9
key 5space, 32
key 6delete, 127
key 6escape, 27
key 6return, 13
// AppKit function keys U+F700 through U+F72D
key "7upArrow",       0x809cef, 0xa300
key 9downArrow,     0x819cef, 0xa300
key "9leftArrow",     0x829cef, 0xa300
key 10rightArrow,   0x839cef, 0xa300
key 13deleteForward,0xa89cef, 0xa300
key 4home,          0xa99cef, 0xa300
key 3end,           0xab9cef, 0xa300
key 6pageUp,        0xac9cef, 0xa300
key 8pageDown,      0xad9cef, 0xa300

.macro action name, keyname
.globl _$s7SwiftUI16KeyboardShortcutV\name\()ACvgZ
_$s7SwiftUI16KeyboardShortcutV\name\()ACvgZ:
    str xzr, [x8, #16]
    b _$s7SwiftUI13KeyEquivalentV\keyname\()ACvgZ
.endm
action 12cancelAction, 6escape
action 13defaultAction, 6return

.macro modifier name, bit
.globl _$s7SwiftUI14EventModifiersV\name\()ACvgZ
_$s7SwiftUI14EventModifiersV\name\()ACvgZ:
    mov x0, #(1 << \bit)
    ret
.endm
modifier 8capsLock, 16
modifier 5shift, 17
modifier 7control, 18
modifier 6option, 19
modifier 7command, 20
