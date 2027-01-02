#import "../Tables.h"
#import "../NSTableColumn.h"
#import <Foundation/NSArray.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

@interface Row : NSView {
@public NSInteger key;
    id edited;
}
@end
@implementation Row
@end

static int ascending(const void *a, const void *b) {
    NSInteger left = (*(Row *const *)a)->key, right = (*(Row *const *)b)->key;
    return (left > right) - (left < right);
}
static int descending(const void *a, const void *b) { return ascending(b, a); }

@interface Model : NSObject <NSTableViewDataSource, NSTableViewDelegate> {
@public
    Row *rows[10000];
    NSInteger count, cells, views;
    NSTableColumn *column;
    NSArray *previous;
    BOOL mutant;
}
@end
@implementation Model
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table { return count; }
- (id)tableView:(NSTableView *)table objectValueForTableColumn:(NSTableColumn *)col
            row:(NSInteger)i {
    assert(col == column && i >= 0 && i < count);
    cells++;
    return rows[i];
}
- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)col
                  row:(NSInteger)i {
    assert(col == column && i >= 0 && i < count);
    views++;
    return rows[i];
}
- (void)tableView:(NSTableView *)table setObjectValue:(id)value
   forTableColumn:(NSTableColumn *)col row:(NSInteger)i {
    assert(col == column && i >= 0 && i < count);
    rows[i]->edited = value;
}
- (void)tableView:(NSTableView *)table sortDescriptorsDidChange:(NSArray *)old {
    assert(old == previous);
    previous = [table sortDescriptors];
    qsort(rows, count, sizeof *rows, previous->descending ? descending : ascending);
    if (mutant) {
        Row *first = rows[0];
        memmove(rows, rows + 1, (count - 1) * sizeof *rows);
        rows[count - 1] = first;
    }
    [table reloadData];
}
@end

int main(int argc, char **argv) {
    assert(argc == 7);
    NSInteger n = atol(argv[1]), h = atol(argv[2]), viewport = atol(argv[3]);
    NSInteger edit = atol(argv[4]), key = atol(argv[5]);
    assert(n == 10000 && viewport == 5 * h && h > 1 && edit >= 0 && edit < n);
    NSRect frame = {{0, 0}, {240, viewport}};
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:frame];
    NSTableView *table = [[NSTableView alloc] initWithFrame:frame];
    Model *model = [Model alloc];
    NSArray *identifier = [NSArray alloc];
    model->column = [[NSTableColumn alloc] initWithIdentifier:identifier];
    assert([model->column identifier] == identifier);
    [identifier release];
    NSCell *prototype = [[NSCell alloc] init];
    [model->column setDataCell:prototype];
    [prototype release];
    model->mutant = !strcmp(argv[6], "mutant");
    [table addTableColumn:model->column];
    [table setRowHeight:h];
    [table setDelegate:model];
    [scroll setDocumentView:table];
    [table setDataSource:model];
    assert([table rowsInRect:frame].length == 0);
    for (NSInteger i = 0; i < n; i++) {
        model->rows[i] = [Row alloc];
        model->rows[i]->key = i;
    }
    model->count = n;
    [table reloadData];
    assert([table numberOfRows] == n);
    NSClipView *clip = [scroll contentView];
    [clip scrollToPoint:(NSPoint){0, -5}];
    assert([clip bounds].origin.y == 0);
    [clip scrollToPoint:(NSPoint){0, h + 0.5}];
    NSRange partial = [table rowsInRect:[scroll documentVisibleRect]];
    assert(partial.location == 1 && partial.length == 6);
    [table scrollRowToVisible:n - 1];
    NSRect thumb = [scroll tirolThumbRect];
    assert(thumb.origin.x + thumb.size.width == 240 && thumb.size.height > 0);
    assert(__builtin_fabs(thumb.origin.y + thumb.size.height - viewport) < 1e-8);
    [clip scrollToPoint:(NSPoint){0, n * h + 1}];
    assert([clip bounds].origin.y == n * h - viewport);
    [table scrollRowToVisible:0];
    assert([clip bounds].origin.y == 0 && !model->cells && !model->views);
    assert(![table preparedCellAtColumn:0 row:n]);
    assert(![table viewAtColumn:0 row:-1 makeIfNecessary:YES]);
    if (!strcmp(argv[6], "invalid")) [table tirolCommitValue:nil atRow:n];

    NSArray *down = [NSArray alloc], *up = [NSArray alloc];
    down->descending = YES;
    [table setSortDescriptors:down];
    for (NSInteger page = 0; page < n; page += 5) {
        [table scrollRowToVisible:page + 4];
        NSRange visible = [table rowsInRect:[scroll documentVisibleRect]];
        assert(visible.location == (unsigned long)page && visible.length == 5);
        for (NSInteger i = page; i < page + 5; i++) {
            Row *cell = [table preparedCellAtColumn:0 row:i]->value;
            Row *view = (Row *)[table viewAtColumn:0 row:i makeIfNecessary:YES];
            if (cell != view || cell->key != n - i - 1) {
                fprintf(stderr, "data mismatch row=%ld expected=%ld actual=%ld\n",
                        i, n - i - 1, cell->key);
                return 2;
            }
        }
    }
    assert(model->cells == n && model->views == n);
    [table scrollRowToVisible:edit];
    assert([clip bounds].origin.y == edit * h);
    [table tirolCommitValue:up atRow:edit];
    [table setSortDescriptors:up];
    for (NSInteger i = 0; i < n; i++) {
        Row *row = [table preparedCellAtColumn:0 row:i]->value;
        assert(row->key == i && row->edited == (i == key ? up : nil));
    }
    model->count = 2;
    [table reloadData];
    assert([clip bounds].origin.y == 0 && [scroll tirolThumbRect].size.height == 0);
    assert([scroll documentVisibleRect].size.height == 2 * h);
    [scroll setFrameSize:(NSSize){200, h}];
    assert([clip bounds].size.height == h);
    [scroll setDocumentView:nil];
    assert(![table superview]);
    assert([scroll documentVisibleRect].size.height == 0);
    [scroll release];
    [table release];
    [down release];
    [up release];
    [model->column release];
    for (NSInteger i = 0; i < n; i++) [model->rows[i] release];
    [model release];
    printf("host rows=%ld pages=%ld edit=%ld id=%ld OK\n", n, n / 5, edit, key);
}
