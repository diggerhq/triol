// Leave the sentinel reachable if a broken provider returns.
extern void abort(void);
int main(void) {
    abort();
    return 93;
}
