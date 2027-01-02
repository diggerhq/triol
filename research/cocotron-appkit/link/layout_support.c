/* Original Mach reply encoder for the LP64 L04 research build. */
typedef unsigned int word;
_Static_assert(sizeof(word) == 4, "Mach header word");
extern unsigned char NDR_record[8];

void mig_reply_setup(const void *request, void *reply) {
    word header[6];
    __builtin_memcpy(header, request, sizeof header);
    const word route[] = {(header[0] >> 8) & 31u, 36, header[3], 0};
    const word id = header[5] + 100u;
    unsigned char *bytes = reply;
    __builtin_memcpy(bytes, route, sizeof route);
    /* The voucher and return code belong to the caller. */
    __builtin_memcpy(bytes + 20, &id, sizeof id);
    __builtin_memcpy(bytes + 24, NDR_record, 8);
}

/* The legacy interface projects the six public words out of auditinfo_addr.
 * Use the existing BSD 357 wrapper. BSD 355 no longer implements getaudit. */
extern int getaudit_addr(void *, int);

int getaudit(void *legacy) {
    _Alignas(8) word record[12];
    int result = getaudit_addr(record, sizeof record);
    if (result != 0)
        return result;
    const word fields[] = {record[0], record[1], record[2], record[3], record[5], record[9]};
    __builtin_memcpy(legacy, fields, sizeof fields);
    return 0;
}

/* Research-only Darling ABI. No darlingserver identity cache is available. */
int __darling_get_platform_identity(void *identity) {
    (void)identity;
    return 5; /* EIO, no identity supplied */
}
