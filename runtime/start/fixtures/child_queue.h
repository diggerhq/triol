/* Signed raw BSD calls. Queues share the file table with console and pipe
 * descriptors and the worker in this process, never with the fork child. */
static long new_queue(void) {
  return file_call(362,0,0,0,0);
}

static int kqueue_probe(void) {
  long first = new_queue();
  if (first == -78) return 78;
  if (first != 3 || file_call(92,3,1,0,0) != 1 || file_call(92,3,3,0,0) != 2) return 136;
  if (file_call(41,3,0,0,0) != 4 || file_call(92,4,1,0,0)) return 137;
  long pid = current_pid(), child = file_call(2,0,0,0,0);
  if (pid != current_pid()) {
    if (file_call(6,3,0,0,0) != -9 || file_call(92,4,1,0,0) != -9 ||
        new_queue() != 3 || new_queue() != 4 || file_call(92,3,2,0,0)) return 138;
    const char *args[] = {"/bin/c05prog","U",0};
    file_call(59,(u64)args[0],(u64)args,(u64)(args+2),0);
    return 139;
  }
  unsigned status = 0;
  if (child <= 0 || file_call(7,child,(u64)&status,0,0) != child) return 140;
  if (status != 37*256) return status ? status>>8 : 141;
  if (file_call(92,3,1,0,0) != 1 || file_call(6,3,0,0,0) ||
      file_call(6,3,0,0,0) != -9 || new_queue() != 3) return 142;
  for (int i=5; i<=10; ++i) if (new_queue() != i) return 143;
  if (new_queue() != -24 || file_call(90,1,4,0,0) != 4 ||
      new_queue() != 11 || new_queue() != -24) return 144;
  if (file_call(399,11,0,0,0) || new_queue() != 11) return 145;
  return 37;
}

static int queue_exec_probe(void) {
  if (file_call(92,3,1,0,0) != -9 || file_call(92,4,1,0,0) != -9 || new_queue() != 3) return 146;
  int err = worker_round(0);
  if (err) return err;
  if (new_queue() != 4 || file_call(3,4,0,0,0) != -22) return 147;
  return 37;
}
