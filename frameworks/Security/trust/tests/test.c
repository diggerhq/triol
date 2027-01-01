#define _GNU_SOURCE
#include "../security.h"
#include <assert.h>
#include <dirent.h>
#include <fcntl.h>
#include <openssl/pem.h>
#include <string.h>
#include <unistd.h>

static void chain(char **argv) {
    unsigned char buf[65537];
    FILE *f = fopen("leaf.der", "rb");
    assert(f);
    size_t n = fread(buf, 1, sizeof buf, f);
    fclose(f);
    assert(n && n < sizeof buf);
    X509 *leaf = certificate(buf, n);
    assert(leaf && !certificate(buf, n-1));
    buf[n] = 0;
    assert(!certificate(buf, n+1));
    EVP_PKEY *key = X509_get_pubkey(leaf);
    assert(key && EVP_PKEY_bits(key) == 256);
    EVP_PKEY_free(key);

    time_t at = time(NULL);
    X509_STORE *store = X509_STORE_new();
    assert(store && evaluate(leaf, store, at) == UNTRUSTED);
    assert(X509_STORE_load_file(store, "ca.pem") == 1);
    assert(evaluate(leaf, store, at) == OK);
    int status = evaluate(leaf, store, at + atoi(argv[1]));
    assert(status == atoi(argv[2]));
    printf("PASS DER bounds, public key, empty store, local TLS chain, expired leaf %d\n", status);
    X509_STORE_free(store);
    X509_free(leaf);
}

static void keychain(void) {
    const unsigned char secret[] = "test-only\0binary value";
    unsigned char out[MAX_VALUE];
    size_t n;
    struct session user = {.dir=open("db", O_RDONLY|O_DIRECTORY), .group="team"};
    assert(user.dir >= 0 && !SecRandomCopyBytes(NULL, 32, user.key));
    assert(!SecRandomCopyBytes(NULL, 32, user.index_key));
    assert(SecRandomCopyBytes(&user, 32, out) == PARAM);
    struct query q = {"team", "example", "sam"};
    assert(item_add(&user, q, secret, MAX_VALUE+1) == PARAM);
    assert(item_add(&user, q, secret, sizeof secret) == OK);
    assert(item_add(&user, q, secret, sizeof secret) == DUPLICATE);
    close(user.dir);
    DIR *dir = opendir("db");
    assert(dir);
    user.dir = dirfd(dir);
    assert(item_copy(&user, q, out, &n) == OK);
    assert(n == sizeof secret && !memcmp(out, secret, n));
    struct session other = user;
    other.group = "foreign";
    assert(item_copy(&other, q, out, &n) == DENIED && !n);
    assert(item_add(&other, q, secret, sizeof secret) == DENIED);
    other = user;
    assert(!SecRandomCopyBytes(NULL, 32, other.key));
    assert(item_copy(&other, q, out, &n) == FAILURE && !n);
    assert(!SecRandomCopyBytes(NULL, 32, other.index_key));
    assert(item_copy(&other, q, out, &n) == MISSING && !n);
    struct dirent *e;
    do { e = readdir(dir); } while (e && e->d_name[0] == '.');
    assert(e && strlen(e->d_name) == 64);
    int fd = openat(user.dir, e->d_name, O_RDWR);
    assert(fd >= 0);
    ssize_t got = read(fd, out, sizeof out);
    assert(got > 0 && !memmem(out, got, secret, sizeof secret));
    out[got-1] ^= 1;
    assert(pwrite(fd, out+got-1, 1, got-1) == 1);
    memset(out, 0xa5, sizeof out);
    assert(item_copy(&user, q, out, &n) == FAILURE && !n);
    for (size_t i = 0; i < sizeof out; i++) assert(out[i] == 0xa5);
    assert(!ftruncate(fd, 1));
    assert(item_copy(&user, q, out, &n) == FAILURE && !n);
    close(fd);
    closedir(dir);
    puts("PASS encrypted reopen, duplicate, bounds, group, user, corruption, truncation");
}

int main(int argc, char **argv) {
    assert(argc == 3);
    puts(OpenSSL_version(OPENSSL_VERSION));
    chain(argv);
    keychain();
}
