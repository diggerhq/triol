/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
/*
 * Bookkeeping TRE keeps for the "last matched" sub-expression of each
 * branch. The field names and order are the interface TRE's compiler and
 * matchers (regex/TRE/lib, BSD) use; the "_pre" forms are built while
 * compiling and flattened into the plain forms afterwards.
 */
#ifndef __TRE_LAST_MATCHED_H__
#define __TRE_LAST_MATCHED_H__
#include <bitstring.h>

struct _tre_last_matched_pre;
struct _tre_last_matched;

typedef struct _tre_last_matched_branch_pre {
	struct _tre_last_matched_branch_pre *next;
	struct _tre_last_matched_pre *last_matched;
	int n_last_matched;
	int cmp_tag;
	int n_tags;
	int tot_branches;
	int tot_last_matched;
	int tot_tags;
	bitstr_t tags[0];	/* n_tags bits, allocated with the node */
} tre_last_matched_branch_pre_t;

typedef struct _tre_last_matched_pre {
	struct _tre_last_matched_pre *next;
	tre_last_matched_branch_pre_t *branches;
	int n_branches;
	int start_tag;
	int tot_branches;
	int tot_last_matched;
	int tot_tags;
} tre_last_matched_pre_t;

typedef struct _tre_last_matched_branch {
	int *tags;
	struct _tre_last_matched *last_matched;
	int n_last_matched;
	int cmp_tag;
	int n_tags;
} tre_last_matched_branch_t;

typedef struct _tre_last_matched {
	tre_last_matched_branch_t *branches;
	int n_branches;
	int start_tag;
} tre_last_matched_t;

#endif /* __TRE_LAST_MATCHED_H__ */
