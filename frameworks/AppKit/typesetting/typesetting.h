// SPDX-License-Identifier: Apache-2.0
// U04-2: attributed line breaking, paragraph style and incremental layout.
// Private C11 core with no CoreText dependency. Glyph metrics come from a
// caller-supplied TsMetrics interface (Q03 later, a deterministic stub now).
#ifndef TIROL_U04_2_TYPESETTING_H
#define TIROL_U04_2_TYPESETTING_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <uchar.h>

// Fixed maxima. Every operation that would exceed one fails with TS_OVERFLOW
// and leaves its output unchanged.
enum {
    TS_TEXT_MAX = 8192,      // UTF-16 code units
    TS_RUN_MAX = 512,        // attribute runs
    TS_ATTR_MAX = 64,        // attribute sets
    TS_STYLE_MAX = 16,       // paragraph styles
    TS_PARA_MAX = 1024,      // paragraphs, including the trailing empty one
    TS_LINE_MAX = 4096,      // line fragments
    TS_SEG_MAX = 8192,       // segments (line pieces of one attribute run)
};

typedef enum { TS_OK = 0, TS_INVALID, TS_OVERFLOW } TsStatus;

// Half-open UTF-16 range.
typedef struct { uint32_t start, length; } TsRange;

// ---------------------------------------------------------------- UAX #14

// Line break classes (UAX #14 names). Resolved per LB1 before use:
// AI, SG, XX -> AL; SA -> CM for combining marks, else AL; CJ -> NS.
typedef enum {
    TS_LB_BK, TS_LB_CR, TS_LB_LF, TS_LB_NL, TS_LB_SP, TS_LB_ZW, TS_LB_ZWJ,
    TS_LB_CM, TS_LB_WJ, TS_LB_GL, TS_LB_BA, TS_LB_HY, TS_LB_BB, TS_LB_B2,
    TS_LB_CB, TS_LB_CL, TS_LB_CP, TS_LB_EX, TS_LB_IS, TS_LB_SY, TS_LB_OP,
    TS_LB_QU, TS_LB_NS, TS_LB_IN, TS_LB_NU, TS_LB_PR, TS_LB_PO, TS_LB_AL,
    TS_LB_HL, TS_LB_ID, TS_LB_EB, TS_LB_EM, TS_LB_RI, TS_LB_JL, TS_LB_JV,
    TS_LB_JT, TS_LB_H2, TS_LB_H3, TS_LB_COUNT
} TsBreakClass;

// Break action before a code unit. Values at trailing surrogates are always
// TS_BREAK_NO. Position 0 is TS_BREAK_NO (LB2); the end of text is a break
// (LB3) and is reported separately by the caller's length.
typedef enum { TS_BREAK_NO = 0, TS_BREAK_ALLOWED, TS_BREAK_MANDATORY } TsBreak;

TsBreakClass ts_break_class(uint32_t scalar);
// Writes out[i] = action before unit i for i in [0, length). Unpaired
// surrogates are treated as AL (LB1, SG). No allocation, no reentry.
void ts_breaks(const char16_t *text, uint32_t length, TsBreak *out);

// ------------------------------------------------------- font metrics (Q03)

// All geometry is in signed 26.6 fixed point ("units").
typedef struct { int32_t ascent, descent, leading; } TsLineMetrics;
typedef struct {
    void *context;
    // Advance of one scalar in the given font. Must be >= 0 and deterministic.
    int32_t (*advance)(void *context, uint32_t font, uint32_t size, uint32_t scalar);
    TsLineMetrics (*line)(void *context, uint32_t font, uint32_t size);
} TsMetrics;

// ----------------------------------------------------- attributes and styles

typedef enum { TS_ALIGN_LEFT, TS_ALIGN_RIGHT, TS_ALIGN_CENTER,
               TS_ALIGN_JUSTIFIED, TS_ALIGN_NATURAL } TsAlignment;
typedef enum { TS_WRAP_WORD, TS_WRAP_CHAR, TS_WRAP_CLIP, TS_TRUNCATE_HEAD,
               TS_TRUNCATE_TAIL, TS_TRUNCATE_MIDDLE } TsLineBreakMode;

// NSParagraphStyle semantics. tail_indent > 0 is measured from the leading
// edge, <= 0 from the trailing edge. Heights of 0 mean "no limit".
typedef struct {
    TsAlignment alignment;
    TsLineBreakMode mode;
    int32_t first_head_indent, head_indent, tail_indent;
    int32_t line_spacing, spacing_before, spacing_after;
    int32_t min_line_height, max_line_height;
} TsParagraphStyle;

typedef struct { uint32_t font, size; uint16_t style; } TsAttributes;
typedef struct { uint32_t length; uint16_t attrs; } TsRun;

// Attributed text. Runs cover [0, length) exactly, have non-zero length and
// adjacent runs differ. A paragraph takes its style from its first unit;
// the empty paragraph at the end takes it from the preceding unit, or from
// typing_attrs when the text is empty.
typedef struct {
    char16_t units[TS_TEXT_MAX];
    uint32_t length;
    TsRun runs[TS_RUN_MAX];
    uint32_t run_count;
    TsAttributes attrs[TS_ATTR_MAX];
    uint32_t attr_count;
    TsParagraphStyle styles[TS_STYLE_MAX];
    uint32_t style_count;
    uint16_t typing_attrs;
} TsText;

// What an edit did, in terms of the text before it: `replaced` in the old
// text became `inserted` units. Attribute-only edits have inserted ==
// replaced.length.
typedef struct { TsRange replaced; uint32_t inserted; } TsEdit;

TsStatus ts_text_init(TsText *);
TsStatus ts_add_style(TsText *, TsParagraphStyle, uint16_t *id);
TsStatus ts_add_attrs(TsText *, TsAttributes, uint16_t *id);
// Replaces `range` with `units`, which take attribute set `attrs`. Rejects
// ranges that split a surrogate pair and unpaired surrogates in `units`.
TsStatus ts_replace(TsText *, TsRange range, const char16_t *units, uint32_t count,
                    uint16_t attrs, TsEdit *edit);
TsStatus ts_set_attrs(TsText *, TsRange range, uint16_t attrs, TsEdit *edit);
uint16_t ts_attrs_at(const TsText *, uint32_t offset);

// ------------------------------------------------------------------ layout

enum { TS_SEG_ELLIPSIS = 1 };
enum { TS_PARA_LONE_CR = 1 };
enum { TS_LINE_TRUNCATED = 1, TS_LINE_CLIPPED = 2, TS_LINE_EMERGENCY = 4 };

// Stored relative to the owning paragraph (starts) and line (x) so edits
// elsewhere never touch them. Use ts_line_at / ts_segment_at for absolute
// values.
typedef struct {
    uint32_t start, length;  // units; ellipsis segments have length 0
    int32_t x, width;
    uint16_t attrs, flags;
} TsSegment;

typedef struct {
    uint32_t start, length;  // units, including trailing spaces and terminator
    int32_t x, y, width, height, baseline;  // width excludes trailing spaces
    uint32_t flags;
    uint32_t elided_start, elided_length;   // hidden units when truncated
    uint32_t seg_first, seg_count;
} TsLine;

typedef struct {
    uint32_t start, length;  // units, including the terminator
    int32_t y;               // top, including spacing_before
    int32_t height;          // lines + spacing; excludes spacing_before
    int32_t before;          // style spacing_before; not applied to the first
    uint32_t flags;          // TS_PARA_LONE_CR: terminator is CR without LF
    uint32_t line_first, line_count;
} TsParagraph;

typedef struct {
    uint32_t paragraphs;     // paragraphs laid out by the last call
    TsRange units;           // the text range they cover (new text)
    uint32_t reused;         // paragraphs kept from the previous layout
} TsLayoutStats;

// Borrowed for the layout lifetime. prepare writes paragraph-relative
// cluster starts [0,n] (including both endpoints) and nonnegative advances
// [0,n), zero off starts. Preserve mandatory breaks. line receives absolute
// ranges and may refine the fitted advances in place (line-relative, same
// clusters). Fitting uses prepare's widths, so include edge kerning there.
typedef struct {
    void *context;
    TsStatus (*prepare)(void *, const TsText *, TsRange paragraph, bool *, int32_t *);
    TsStatus (*line)(void *, const TsText *, TsRange paragraph, TsRange line, int32_t *);
} TsShaper;

typedef struct {
    int32_t width;           // container width (units), > 0
    TsMetrics metrics;
    TsShaper shaper;
    bool clusters[TS_TEXT_MAX + 1];
    TsParagraph paras[TS_PARA_MAX];
    uint32_t para_count;
    TsLine lines[TS_LINE_MAX];
    uint32_t line_count;
    TsSegment segs[TS_SEG_MAX];
    uint32_t seg_count;
    int32_t height;
    uint32_t text_length;    // length of the text this layout describes
    TsLayoutStats stats;
    // Scratch for incremental relayout.
    TsParagraph scratch_paras[TS_PARA_MAX];
    TsLine scratch_lines[TS_LINE_MAX];
    TsSegment scratch_segs[TS_SEG_MAX];
    TsBreak breaks[TS_TEXT_MAX];
    int32_t advances[TS_TEXT_MAX];
    uint16_t unit_attrs[TS_TEXT_MAX];
} TsLayout;

// Full layout of `text` into a container `width` units wide.
TsStatus ts_layout(TsLayout *, const TsText *text, int32_t width, TsMetrics metrics);
TsStatus ts_layout_shaped(TsLayout *, const TsText *, int32_t width, TsMetrics, TsShaper);
// Incremental layout after `edit` was applied to the text this layout was
// built from. Only paragraphs the edit touched are laid out again; the
// result equals ts_layout on the edited text. On failure the layout is
// emptied (para_count == 0) and must be rebuilt with ts_layout.
TsStatus ts_relayout(TsLayout *, const TsText *text, TsEdit edit);

// Absolute copies. Return false when the index is out of range.
bool ts_line_at(const TsLayout *, uint32_t index, TsLine *out);
bool ts_segment_at(const TsLayout *, uint32_t line, uint32_t index, TsSegment *out);
// Index of the line containing unit `offset` (offset == length: last line).
uint32_t ts_line_for_offset(const TsLayout *, uint32_t offset);

#endif
