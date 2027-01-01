#pragma once
#include <sys/_types/_pid_t.h>
#define WNOHANG 1
#define WUNTRACED 2
#define WEXITSTATUS(s) (((s)>>8)&255)
#define WTERMSIG(s) ((s)&127)
#define WSTOPSIG(s) WEXITSTATUS(s)
#define WIFEXITED(s) (WTERMSIG(s)==0)
#define WIFSTOPPED(s) (WTERMSIG(s)==127 && WSTOPSIG(s)!=19)
#define WIFSIGNALED(s) (WTERMSIG(s)!=0 && WTERMSIG(s)!=127)
__BEGIN_DECLS
pid_t wait(int *);
pid_t waitpid(pid_t, int *, int);
__END_DECLS
