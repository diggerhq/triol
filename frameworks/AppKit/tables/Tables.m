#import "Tables.h"
#import "NSTableColumn.h"
#import <Foundation/NSArray.h>

@implementation NSTableColumn
- (id)initWithIdentifier:(id)identifier {
    if ((self = [super init])) _identifier = [identifier copy];
    return self;
}
- (id)identifier { return _identifier; }
- (void)setDataCell:(NSCell *)cell {
    [cell retain];
    [_dataCell release];
    _dataCell = cell;
}
- (NSCell *)dataCell { return _dataCell; }
- (void)dealloc {
    [_identifier release];
    [_dataCell release];
    [super dealloc];
}
@end

@implementation NSClipView
- (BOOL)isFlipped { return YES; }
- (NSView *)documentView { return _document; }
- (void)setDocumentView:(NSView *)view {
    if (_document == view) return;
    [_document removeFromSuperview];
    _document = view;
    if (view) [self addSubview:view];
    [self scrollToPoint:(NSPoint){0, 0}];
}
- (NSRect)documentVisibleRect {
    if (!_document) return (NSRect){0};
    NSRect rect = [self bounds];
    NSSize size = [_document frame].size;
    if (rect.size.width > size.width) rect.size.width = size.width;
    if (rect.size.height > size.height) rect.size.height = size.height;
    return rect;
}
- (void)scrollToPoint:(NSPoint)point {
    if (!__builtin_isfinite(point.y) || point.x != 0)
        TirolTablesUnsupported("u05_scroll");
    CGFloat limit = _document ? [_document frame].size.height - [self bounds].size.height : 0;
    if (point.y > limit) point.y = limit;
    if (point.y < 0) point.y = 0;
    [self setBoundsOrigin:point];
}
@end

@implementation NSScrollView
- (id)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _clip = [[NSClipView alloc] initWithFrame:[self bounds]];
        [self addSubview:_clip];
        [_clip release];
    }
    return self;
}
- (NSClipView *)contentView { return _clip; }
- (void)setDocumentView:(NSView *)view { [_clip setDocumentView:view]; }
- (NSView *)documentView { return [_clip documentView]; }
- (NSRect)documentVisibleRect { return [_clip documentVisibleRect]; }
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    [_clip setFrameSize:size];
    [_clip scrollToPoint:[_clip bounds].origin];
}
- (NSRect)tirolThumbRect {
    NSSize size = [_clip bounds].size;
    if (![self documentView]) return (NSRect){0};
    CGFloat extent = [[self documentView] frame].size.height;
    if (extent <= size.height || size.height <= 0 || size.width <= 0)
        return (NSRect){0};
    CGFloat width = size.width < 6 ? size.width : 6;
    CGFloat fraction = size.height / extent;
    return (NSRect){{size.width - width, [_clip bounds].origin.y * fraction},
                    {width, size.height * fraction}};
}
@end

@implementation NSTableView
- (id)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) _height = 20;
    return self;
}
- (void)dealloc {
    [_column release];
    [_sort release];
    [super dealloc];
}
- (BOOL)isFlipped { return YES; }
- (void)setDataSource:(id<NSTableViewDataSource>)source {
    _source = source;
    [self reloadData];
}
- (void)setDelegate:(id<NSTableViewDelegate>)provider { _provider = provider; }
- (void)addTableColumn:(NSTableColumn *)column {
    if (_column || !column) TirolTablesUnsupported("u05_column");
    _column = [column retain];
}
- (NSInteger)numberOfRows { return _count; }
- (CGFloat)rowHeight { return _height; }
- (void)setRowHeight:(CGFloat)height {
    if (!(height >= 1 && height <= 65536)) TirolTablesUnsupported("u05_height");
    _height = height;
    [self reloadData];
}
- (void)reloadData {
    NSInteger count = [_source numberOfRowsInTableView:self];
    if (count < 0 || count > 1000000) TirolTablesUnsupported("u05_count");
    _count = count;
    [self setFrameSize:(NSSize){[self frame].size.width, count * _height}];
    NSClipView *clip = (NSClipView *)[self superview];
    if ([clip isKindOfClass:[NSClipView class]])
        [clip scrollToPoint:[clip bounds].origin];
}
- (NSRect)rectOfRow:(NSInteger)row {
    if (row < 0 || row >= _count) return (NSRect){0};
    return (NSRect){{0, row * _height}, {[self frame].size.width, _height}};
}
- (NSRange)rowsInRect:(NSRect)rect {
    CGFloat start = rect.origin.y, end = start + rect.size.height;
    CGFloat extent = _count * _height;
    if (!_count || !(rect.size.height > 0 && start < extent && end > 0 &&
                     rect.size.width > 0 && rect.origin.x < [self frame].size.width &&
                     rect.origin.x + rect.size.width > 0)) return (NSRange){0};
    NSInteger first = start <= 0 ? 0 : (NSInteger)(start / _height);
    NSInteger past = end >= extent ? _count : (NSInteger)__builtin_ceil(end / _height);
    return (NSRange){first, past - first};
}
- (void)scrollRowToVisible:(NSInteger)row {
    if (row < 0 || row >= _count) return;
    NSClipView *clip = (NSClipView *)[self superview];
    if (![clip isKindOfClass:[NSClipView class]]) TirolTablesUnsupported("u05_clip");
    NSRect viewport = [clip bounds];
    CGFloat top = row * _height, bottom = top + _height;
    if (top < viewport.origin.y || viewport.size.height < _height)
        [clip scrollToPoint:(NSPoint){0, top}];
    else if (bottom > viewport.origin.y + viewport.size.height)
        [clip scrollToPoint:(NSPoint){0, bottom - viewport.size.height}];
}
- (NSCell *)preparedCellAtColumn:(NSInteger)column row:(NSInteger)row {
    if (column || row < 0 || row >= _count) return nil;
    if (!_column || ![(id)_source respondsToSelector:@selector(tableView:objectValueForTableColumn:row:)])
        TirolTablesUnsupported("u05_cell");
    NSCell *cell = [_column dataCell];
    if (!cell) TirolTablesUnsupported("u05_cell");
    [cell setObjectValue:[_source tableView:self objectValueForTableColumn:_column row:row]];
    return cell;
}
- (NSView *)viewAtColumn:(NSInteger)column row:(NSInteger)row makeIfNecessary:(BOOL)make {
    if (column || row < 0 || row >= _count) return nil;
    if (!make || !_column || !_provider) TirolTablesUnsupported("u05_view");
    return [_provider tableView:self viewForTableColumn:_column row:row];
}
- (NSArray *)sortDescriptors { return _sort; }
- (void)setSortDescriptors:(NSArray *)descriptors {
    if (![(id)_source respondsToSelector:@selector(tableView:sortDescriptorsDidChange:)])
        TirolTablesUnsupported("u05_sort");
    NSArray *old = _sort;
    _sort = [descriptors copy];
    // The data source owns ordering and calls reloadData after sorting.
    [_source tableView:self sortDescriptorsDidChange:old];
    [old release];
}
- (void)tirolCommitValue:(id)value atRow:(NSInteger)row {
    if (row < 0 || row >= _count || !_column ||
        ![(id)_source respondsToSelector:@selector(tableView:setObjectValue:forTableColumn:row:)])
        TirolTablesUnsupported("u05_edit");
    [_source tableView:self setObjectValue:value forTableColumn:_column row:row];
}
@end
