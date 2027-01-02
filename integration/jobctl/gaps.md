# I05-3 guest gaps (v0)

Each key is argv[1] in a separate C05 boot. The selector is the first call
under test after getpid. The last three rows stop at pipe. A wrong result
here is Darwin ENOSYS (78), returned as -78 and observed as exit 178.
No T0 line is inferred from an errno.

| Key | Interface | BSD | Owner | Guest result |
|---|---|---|---|---|
| a | setsid | 147 | K11/K14 | wrong result (ENOSYS) |
| b | setpgid | 82 | K11/K14 | wrong result (ENOSYS) |
| c | getpgrp | 81 | K11/K14 | wrong result (ENOSYS) |
| d | tcsetpgrp | 54 | K14 | wrong result (ENOSYS) |
| e | tcgetpgrp/TIOCGPGRP | 54 | K14 | wrong result (ENOSYS) |
| f | TIOCSPGRP | 54 | K14 | wrong result (ENOSYS) |
| g | SIGCHLD | 37 | K03/F06 | wrong result (ENOSYS) |
| h | SIGTSTP | 37 | K03/K14 | wrong result (ENOSYS) |
| i | SIGTTIN | 37 | K03/K14 | wrong result (ENOSYS) |
| j | SIGTTOU | 37 | K03/K14 | wrong result (ENOSYS) |
| k | SIGCONT | 37 | K03/K11 | wrong result (ENOSYS) |
| l | SIGINT | 37 | K03/K14 | wrong result (ENOSYS) |
| m | waitpid(WUNTRACED) | 7 | F06 | wrong result (ENOSYS) |
| n | waitpid(WCONTINUED) | 7 | F06 | wrong result (ENOSYS) |
| o | wait4(WUNTRACED) | 7 | F06 | wrong result (ENOSYS) |
| p | wait4(WCONTINUED) | 7 | F06 | wrong result (ENOSYS) |
| q | sigsuspend | 111 | K03 | wrong result (ENOSYS) |
| r | pipe | 42 | F06 | wrong result (ENOSYS) |
| s | dup2 | 90 | F06 | wrong result (ENOSYS) |
| t | fcntl(FD_CLOEXEC) | 92 | F06 | wrong result (ENOSYS) |
| u | posix_spawn | 244 | K11/F06 | wrong result (ENOSYS) |
| v | fork | 2 | F06 | wrong result (ENOSYS) |
| w | execve | 59 | K11/F06 | wrong result (ENOSYS) |
| Z | foreground-^Z-fg | 42 | K14/K03/F06 | wrong result (ENOSYS) |
| B | background-read-SIGTTIN | 42 | K14/K03/F06 | wrong result (ENOSYS) |
| P | pipeline-status | 42 | F06 | wrong result (ENOSYS) |
