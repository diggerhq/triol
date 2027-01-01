#include "../ls.h"
#include <assert.h>
#include <string.h>

int main(void) {
    Registry r;
    ls_init(&r);
    assert(ut_conforms(&r, ut_for_extension(&r, "JPEG"), "public.data"));
    assert(!ut_conforms(&r, "public.image", "public.jpeg"));
    Type cycle[] = {{"a","b","aa"}, {"b","a","bb"}};
    Bundle app = {.id="org.test", .name="Test", .path="/Test.app", .executable="Test",
                  .exports=cycle, .nexports=2};
    assert(ls_register(&r,&app) == INVALID);
    assert(!r.count && !ut_for_extension(&r,"aa"));
    cycle[1].parent = "public.text";
    cycle[1].extension = "TXT";
    assert(ls_register(&r,&app) == CONFLICT);
    assert(!ut_for_extension(&r,"aa"));
    cycle[1].extension = "bb";
    assert(ls_register(&r,&app) == OK);
    assert(ut_conforms(&r, "a", "public.item"));
    assert(ls_register(&r,&app) == CONFLICT);
    assert(!workspace_handler(&r,&(Target){.file="test.aa"}));
    Bundle bad = app;
    bad.nexports = (size_t)-1;
    assert(ls_register(&r,&bad) == FULL);
    bad.executable = "../test";
    assert(ls_register(&r,&bad) == INVALID);
    Workspace w = {.registry=r};
    assert(ls_open(&w, "missing", NULL) == NO_HANDLER);
    assert(workspace_application(&r,"test.APP") == &app);
    return 0;
}
