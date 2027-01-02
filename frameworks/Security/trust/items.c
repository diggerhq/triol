#define _POSIX_C_SOURCE 200809L
#include "security.h"
#include <errno.h>
#include <fcntl.h>
#include <openssl/evp.h>
#include <string.h>
#include <unistd.h>

// One v0 record per exact generic-password tuple. The keyed filename also
// authenticates the tuple as GCM associated data. Never put query text in paths.
enum { NAME = 64, IV = 12, TAG = 16, HEADER = 1 + IV + TAG };
static int identify(const struct session *s, struct query q, char name[NAME+1]) {
    if (!s || !s->group || !q.group || !q.service || !q.account) return PARAM;
    if (strcmp(s->group, q.group)) return DENIED;
    unsigned char tuple[3 * 256], hash[32];
    size_t used = 0;
    const char *parts[] = {q.group, q.service, q.account};
    for (int i = 0; i < 3; i++) {
        size_t n = strnlen(parts[i], 256);
        if (!n || n == 256) return PARAM;
        memcpy(tuple + used, parts[i], n + 1);
        used += n + 1;
    }
    if (!EVP_Q_mac(NULL, "HMAC", NULL, "SHA256", NULL, s->index_key, 32,
                   tuple, used, hash, sizeof hash, NULL)) return FAILURE;
    const char digits[] = "0123456789abcdef";
    for (int i = 0; i < NAME; i++)
        name[i] = digits[(hash[i/2] >> (i%2 ? 0 : 4)) & 15];
    name[NAME] = 0;
    return OK;
}

static int transform(const struct session *s, const char *name, unsigned char *record,
                     unsigned char *plain, int n, int seal) {
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    unsigned char *tag = record + 1 + IV, *body = record + HEADER;
    unsigned char *out = seal ? body : plain;
    int len, tail;
    int ok = ctx && EVP_CipherInit_ex(ctx, EVP_aes_256_gcm(), NULL,
                                      s->key, record + 1, seal) &&
        EVP_CipherUpdate(ctx, NULL, &len, (const unsigned char *)name, NAME) &&
        EVP_CipherUpdate(ctx, out, &len, seal ? plain : body, n) && len == n &&
        (seal || EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_TAG, TAG, tag)) &&
        EVP_CipherFinal_ex(ctx, out + len, &tail) && tail == 0 &&
        (!seal || EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_GET_TAG, TAG, tag));
    EVP_CIPHER_CTX_free(ctx);
    return ok;
}

int item_add(const struct session *s, struct query q, const unsigned char *data, size_t n) {
    char name[NAME+1];
    int status = identify(s, q, name);
    if (status) return status;
    unsigned char record[HEADER + MAX_VALUE] = {0};
    if (!data || !n || n > MAX_VALUE) return PARAM;
    if (SecRandomCopyBytes(NULL, IV, record + 1) ||
        !transform(s, name, record, (unsigned char *)data, (int)n, 1)) return FAILURE;
    int fd = openat(s->dir, name, O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC, 0600);
    if (fd < 0) return errno == EEXIST ? DUPLICATE : FAILURE;
    ssize_t written = write(fd, record, HEADER + n);
    if (close(fd) || written != (ssize_t)(HEADER + n)) {
        unlinkat(s->dir, name, 0);
        return FAILURE;
    }
    return OK;
}

int item_copy(const struct session *s, struct query q, unsigned char out[MAX_VALUE], size_t *size) {
    if (!out || !size) return PARAM;
    *size = 0;
    char name[NAME+1];
    int status = identify(s, q, name);
    if (status) return status;
    int fd = openat(s->dir, name, O_RDONLY|O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK);
    if (fd < 0) return errno == ENOENT ? MISSING : FAILURE;
    unsigned char record[HEADER + MAX_VALUE + 1], plain[MAX_VALUE];
    ssize_t got = read(fd, record, sizeof record);
    unsigned char extra;
    int complete = got > HEADER && got < (ssize_t)sizeof record &&
                   record[0] == 0 && read(fd, &extra, 1) == 0;
    close(fd);
    if (!complete) return FAILURE;
    int n = (int)got - HEADER;
    int ok = transform(s, name, record, plain, n, 0);
    if (ok) {
        memcpy(out, plain, n);
        *size = n;
    }
    OPENSSL_cleanse(plain, sizeof plain);
    return ok ? OK : FAILURE;
}
