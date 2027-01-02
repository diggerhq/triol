/* Tirol N08: NSFileHandle (pipe subset), NSPipe, NSTask. Original code, Apache-2.0.
 *
 * Ownership: every object is refcounted; create returns one reference. A launched
 * task holds a reference for its reaper thread until the termination handler has
 * run. Pipe descriptors are FD_CLOEXEC so only the fds a task names reach a child.
 */
#include "tfi_internal.h"

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

/* ---- NSFileHandle ----------------------------------------------------------- */

struct tfi_fh {
    atomic_int refs;
    pthread_mutex_t mu;
    int fd;
    bool close_on_dealloc;
};

tfi_fh *tfi_fh_create(int fd, bool close_on_dealloc) {
    if (fd < 0) return NULL;
    tfi_fh *h = tfi_xcalloc(1, sizeof *h);
    atomic_init(&h->refs, 1);
    pthread_mutex_init(&h->mu, NULL);
    h->fd = fd;
    h->close_on_dealloc = close_on_dealloc;
    return h;
}

tfi_fh *tfi_fh_null_device(void) {
    int fd = open("/dev/null", O_RDWR | O_CLOEXEC);
    return fd < 0 ? NULL : tfi_fh_create(fd, true);
}

tfi_fh *tfi_fh_retain(tfi_fh *h) {
    if (h) atomic_fetch_add(&h->refs, 1);
    return h;
}

void tfi_fh_release(tfi_fh *h) {
    if (!h || atomic_fetch_sub(&h->refs, 1) != 1) return;
    if (h->close_on_dealloc && h->fd >= 0) close(h->fd);
    pthread_mutex_destroy(&h->mu);
    free(h);
}

int tfi_fh_fd(const tfi_fh *h) { return h ? h->fd : -1; }

void tfi_fh_close(tfi_fh *h) {
    if (!h) return;
    pthread_mutex_lock(&h->mu);
    if (h->fd >= 0) close(h->fd);
    h->fd = -1;
    pthread_mutex_unlock(&h->mu);
}

/* Reads run without the lock so a close from another thread is not blocked behind a
 * read; the fd is sampled once. */
static int fh_fd(tfi_fh *h) {
    pthread_mutex_lock(&h->mu);
    int fd = h->fd;
    pthread_mutex_unlock(&h->mu);
    return fd;
}

static tfi_status fh_read(tfi_fh *h, tfi_data *out, bool to_end) {
    out->bytes = NULL;
    out->len = 0;
    int fd = fh_fd(h);
    if (fd < 0) return tfi_fail(TFI_EXC_FILE_HANDLE_OP, "file handle is closed");
    uint8_t chunk[16384];
    for (;;) {
        ssize_t n = read(fd, chunk, sizeof chunk);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) {
            int e = errno;
            tfi_data_free(out);
            return tfi_fail(TFI_EXC_FILE_HANDLE_OP, "%s", strerror(e));
        }
        if (n == 0) break;
        if (!tfi_buf_put(out, chunk, (size_t)n)) {
            /* Reading past TFI_MAX_MESSAGE is not this slice's business. */
            tfi_data_free(out);
            return tfi_fail(TFI_EXC_FILE_HANDLE_OP, "data too large");
        }
        if (!to_end) break;
    }
    if (!out->bytes) {
        out->bytes = tfi_xcalloc(1, 1);
    }
    return TFI_OK;
}

tfi_status tfi_fh_read_to_end(tfi_fh *h, tfi_data *out) { return fh_read(h, out, true); }
tfi_status tfi_fh_available(tfi_fh *h, tfi_data *out) { return fh_read(h, out, false); }

tfi_status tfi_fh_write(tfi_fh *h, const void *bytes, size_t len) {
    int fd = fh_fd(h);
    if (fd < 0) return tfi_fail(TFI_EXC_FILE_HANDLE_OP, "file handle is closed");
    const uint8_t *p = bytes;
    while (len) {
        ssize_t n = write(fd, p, len);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) return tfi_fail(TFI_EXC_FILE_HANDLE_OP, "%s", strerror(errno));
        p += n;
        len -= (size_t)n;
    }
    return TFI_OK;
}

/* ---- NSPipe ----------------------------------------------------------------- */

struct tfi_pipe {
    atomic_int refs;
    tfi_fh *reader, *writer;
};

tfi_pipe *tfi_pipe_create(void) {
    int fds[2];
    if (pipe(fds) != 0) return NULL;
    for (int i = 0; i < 2; i++) fcntl(fds[i], F_SETFD, FD_CLOEXEC);
    tfi_pipe *p = tfi_xcalloc(1, sizeof *p);
    atomic_init(&p->refs, 1);
    p->reader = tfi_fh_create(fds[0], true);
    p->writer = tfi_fh_create(fds[1], true);
    return p;
}

tfi_pipe *tfi_pipe_retain(tfi_pipe *p) {
    if (p) atomic_fetch_add(&p->refs, 1);
    return p;
}

void tfi_pipe_release(tfi_pipe *p) {
    if (!p || atomic_fetch_sub(&p->refs, 1) != 1) return;
    tfi_fh_release(p->reader);
    tfi_fh_release(p->writer);
    free(p);
}

tfi_fh *tfi_pipe_reader(tfi_pipe *p) { return p->reader; }
tfi_fh *tfi_pipe_writer(tfi_pipe *p) { return p->writer; }

/* ---- NSTask ----------------------------------------------------------------- */

typedef enum { T_NEW, T_RUNNING, T_DONE } task_state;

struct tfi_task {
    atomic_int refs;
    pthread_mutex_t mu;
    pthread_cond_t cv;
    task_state state;
    bool reaped;       /* status known; handler may still be running */
    char *path, *cwd;
    char **argv;       /* argv[0] = path, NULL-terminated */
    size_t argc;
    char **envp;       /* NULL = inherit */
    tfi_pipe *pipes[3];
    tfi_fh *fhs[3];
    tfi_task_handler handler;
    void *handler_ctx;
    pid_t pid;
    int status, reason;
    int suspend_count;
};

tfi_task *tfi_task_create(void) {
    tfi_task *t = tfi_xcalloc(1, sizeof *t);
    atomic_init(&t->refs, 1);
    pthread_mutex_init(&t->mu, NULL);
    pthread_cond_init(&t->cv, NULL);
    return t;
}

tfi_task *tfi_task_retain(tfi_task *t) {
    if (t) atomic_fetch_add(&t->refs, 1);
    return t;
}

static void free_strv(char **v) {
    if (!v) return;
    for (char **p = v; *p; p++) free(*p);
    free(v);
}

void tfi_task_release(tfi_task *t) {
    if (!t || atomic_fetch_sub(&t->refs, 1) != 1) return;
    free(t->path);
    free(t->cwd);
    free_strv(t->argv);
    free_strv(t->envp);
    for (int i = 0; i < 3; i++) {
        tfi_pipe_release(t->pipes[i]);
        tfi_fh_release(t->fhs[i]);
    }
    pthread_cond_destroy(&t->cv);
    pthread_mutex_destroy(&t->mu);
    free(t);
}

static char **dup_strv(const char *const *v, size_t n) {
    char **out = tfi_xcalloc(n + 1, sizeof *out);
    for (size_t i = 0; i < n; i++) out[i] = tfi_xstrdup(v[i]);
    return out;
}

/* Lock, check not launched; on failure unlocks. */
static tfi_status lock_unlaunched(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    if (t->state != T_NEW) {
        pthread_mutex_unlock(&t->mu);
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "task already launched");
    }
    return TFI_OK;
}

tfi_status tfi_task_set_path(tfi_task *t, const char *path) {
    if (!path) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "must provide launch path");
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    free(t->path);
    t->path = tfi_xstrdup(path);
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

tfi_status tfi_task_set_arguments(tfi_task *t, const char *const *argv, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (!argv[i]) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "argument %zu is nil", i);
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    free_strv(t->argv);
    /* Slot 0 is filled with the path at launch. */
    t->argv = tfi_xcalloc(n + 2, sizeof *t->argv);
    for (size_t i = 0; i < n; i++) t->argv[i + 1] = tfi_xstrdup(argv[i]);
    t->argc = n;
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

tfi_status tfi_task_set_environment(tfi_task *t, const char *const *envp, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (!envp[i] || !strchr(envp[i], '='))
            return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "environment entry %zu is not KEY=VALUE", i);
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    free_strv(t->envp);
    t->envp = envp ? dup_strv(envp, n) : NULL;
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

tfi_status tfi_task_set_cwd(tfi_task *t, const char *dir) {
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    free(t->cwd);
    t->cwd = dir ? tfi_xstrdup(dir) : NULL;
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

tfi_status tfi_task_set_stdio(tfi_task *t, int which, tfi_pipe *pipe, tfi_fh *fh) {
    if (which < 0 || which > 2 || (pipe && fh))
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "standard stream must be a pipe or a file handle");
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    tfi_pipe_release(t->pipes[which]);
    tfi_fh_release(t->fhs[which]);
    t->pipes[which] = tfi_pipe_retain(pipe);
    t->fhs[which] = tfi_fh_retain(fh);
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

void tfi_task_set_termination_handler(tfi_task *t, tfi_task_handler fn, void *ctx) {
    pthread_mutex_lock(&t->mu);
    t->handler = fn;
    t->handler_ctx = ctx;
    pthread_mutex_unlock(&t->mu);
}

static void *reaper(void *arg) {
    tfi_task *t = arg;
    int st = 0;
    int e;
    do {
        e = tfi_spawn()->wait(t->pid, &st);
    } while (e == EINTR);
    pthread_mutex_lock(&t->mu);
    if (e != 0) {
        /* The child is lost to us (ECHILD): report as exit 1 rather than hang. */
        t->status = 1;
        t->reason = TFI_TERM_EXIT;
    } else if (WIFSIGNALED(st)) {
        t->status = WTERMSIG(st);
        t->reason = TFI_TERM_UNCAUGHT_SIGNAL;
    } else {
        t->status = WEXITSTATUS(st);
        t->reason = TFI_TERM_EXIT;
    }
    t->reaped = true;
    tfi_task_handler fn = t->handler;
    void *ctx = t->handler_ctx;
    pthread_mutex_unlock(&t->mu);
    if (fn) fn(t, ctx);
    pthread_mutex_lock(&t->mu);
    t->state = T_DONE;
    pthread_cond_broadcast(&t->cv);
    pthread_mutex_unlock(&t->mu);
    tfi_task_release(t);
    return NULL;
}

tfi_status tfi_task_launch(tfi_task *t) {
    tfi_status s = lock_unlaunched(t);
    if (s) return s;
    if (!t->path) {
        pthread_mutex_unlock(&t->mu);
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "must provide launch path");
    }
    if (!t->argv) t->argv = tfi_xcalloc(2, sizeof *t->argv);
    t->argv[0] = tfi_xstrdup(t->path);
    int child_fds[3];
    for (int i = 0; i < 3; i++) {
        child_fds[i] = -1;
        if (t->pipes[i])
            child_fds[i] = tfi_fh_fd(i == 0 ? t->pipes[i]->reader : t->pipes[i]->writer);
        else if (t->fhs[i])
            child_fds[i] = tfi_fh_fd(t->fhs[i]);
        if ((t->pipes[i] || t->fhs[i]) && child_fds[i] < 0) {
            free(t->argv[0]);
            t->argv[0] = NULL;
            pthread_mutex_unlock(&t->mu);
            return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "standard stream %d is closed", i);
        }
    }
    pid_t pid = 0;
    int e = tfi_spawn()->spawn(&pid, t->path, t->argv, t->envp ? t->envp : environ, t->cwd, child_fds);
    if (e != 0) {
        free(t->argv[0]);
        t->argv[0] = NULL;
        pthread_mutex_unlock(&t->mu);
        char why[256];
        snprintf(why, sizeof why, "launch path not accessible: %s", strerror(e));
        long code = e == ENOENT || e == ENOTDIR ? TFI_FILE_NO_SUCH_FILE
                    : e == EACCES || e == EPERM ? TFI_FILE_READ_NO_PERMISSION
                                                : TFI_FILE_READ_UNKNOWN;
        return tfi_fail_error(TFI_COCOA_DOMAIN, code, why);
    }
    t->pid = pid;
    t->state = T_RUNNING;
    /* The parent drops its copy of the child's end so the other end sees EOF. */
    for (int i = 0; i < 3; i++)
        if (t->pipes[i]) tfi_fh_close(i == 0 ? t->pipes[i]->reader : t->pipes[i]->writer);
    tfi_task_retain(t);
    pthread_t th;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&th, &at, reaper, t) != 0) tfi_unsupported("task_reaper_thread");
    pthread_attr_destroy(&at);
    pthread_mutex_unlock(&t->mu);
    return TFI_OK;
}

void tfi_task_wait(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    while (t->state == T_RUNNING) pthread_cond_wait(&t->cv, &t->mu);
    pthread_mutex_unlock(&t->mu);
}

bool tfi_task_is_running(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    bool r = t->state == T_RUNNING && !t->reaped;
    pthread_mutex_unlock(&t->mu);
    return r;
}

pid_t tfi_task_pid(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    pid_t p = t->pid;
    pthread_mutex_unlock(&t->mu);
    return p;
}

tfi_status tfi_task_status(tfi_task *t, int *status, int *reason) {
    pthread_mutex_lock(&t->mu);
    tfi_status s = TFI_OK;
    if (t->state == T_NEW)
        s = tfi_fail(TFI_EXC_INVALID_ARGUMENT, "task not launched");
    else if (!t->reaped)
        s = tfi_fail(TFI_EXC_INVALID_ARGUMENT, "task still running");
    else {
        if (status) *status = t->status;
        if (reason) *reason = t->reason;
    }
    pthread_mutex_unlock(&t->mu);
    return s;
}

static tfi_status task_signal(tfi_task *t, int sig) {
    pthread_mutex_lock(&t->mu);
    tfi_status s = TFI_OK;
    if (t->state == T_NEW)
        s = tfi_fail(TFI_EXC_INVALID_ARGUMENT, "task not launched");
    else if (!t->reaped)
        tfi_spawn()->kill(t->pid, sig);
    pthread_mutex_unlock(&t->mu);
    return s;
}

tfi_status tfi_task_terminate(tfi_task *t) { return task_signal(t, SIGTERM); }
tfi_status tfi_task_interrupt(tfi_task *t) { return task_signal(t, SIGINT); }

bool tfi_task_suspend(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    bool ok = t->state == T_RUNNING && !t->reaped;
    if (ok && t->suspend_count++ == 0) ok = tfi_spawn()->kill(t->pid, SIGSTOP) == 0;
    pthread_mutex_unlock(&t->mu);
    return ok;
}

bool tfi_task_resume(tfi_task *t) {
    pthread_mutex_lock(&t->mu);
    bool ok = t->state == T_RUNNING && !t->reaped && t->suspend_count > 0;
    if (ok && --t->suspend_count == 0) ok = tfi_spawn()->kill(t->pid, SIGCONT) == 0;
    pthread_mutex_unlock(&t->mu);
    return ok;
}
