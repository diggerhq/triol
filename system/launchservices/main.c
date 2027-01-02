#include "ls.h"
#include <stdio.h>

/* Guest startup supplies a populated workspace and runtime callbacks. */
extern Workspace *workspace_shared(void);

int main(int argc, char **argv) {
    Status result = open_cli(workspace_shared(), argc, argv);
    if (result == OK) return 0;
    switch (result) {
    case INVALID: fputs("usage: open [-a application] [--] [file | URL ...]\n", stderr); break;
    case NO_HANDLER: fputs("open: no matching application\n", stderr); break;
    case UNSUPPORTED: return 1; /* runtime has already trapped */
    default: fputs("open: request failed\n", stderr);
    }
    return 1;
}
