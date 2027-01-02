// A checked-in listener blocks before the launcher can send. EV_DELETE
// must be committed only once, even if another task retries the wait.
static int queue_listener(void) {
  unsigned service = 0, reply = mach(-26,0,0);
  if (service_call(bootstrap(),reply,402,service_name,72,&service)) return 181;
  if (file_call(372,0,0,0,0) != worker_tid || new_queue() != 3) return 182;
  struct event_qos add = {.ident=service,.filter=-8,.flags=0x385,
                          .fflags=0x0700020e,.tag=0x120109b60UL};
  struct event_qos user = {.ident=7,.filter=-10,.flags=0x21}, out[16];
  struct event_qos bad = add;
  bad.ident = bootstrap(); // only a send right
  if (changes(3,&bad,1,out,16,3) != 1 || out[0].flags != 0x4000 ||
      out[0].data != 45 || changes(3,&add,1,out,16,3) ||
      changes(3,&user,1,0,0,0)) return 183;
  bad = add;
  bad.ident = 0xffff;
  if (changes(3,&bad,1,out,16,3) != 1 || out[0].data != 2) return 208;
  bad = add;
  bad.xflags = 1;
  if (changes(3,&bad,1,0,0,0) != -45) return 203;
  bad.xflags = 0;
  bad.ext[0] = 1;
  if (changes(3,&bad,1,0,0,0) != -45) return 204;
  struct event_qos ready = {.ident=inbox,.filter=-8,.flags=0x385,.tag=0x120109ec0UL};
  if (changes(3,&ready,1,out,16,3)) return 205;
  unsigned data[8192];
  queue_work = 2;
  u64 avail = sizeof data;
  if (qos_call(3,0,0,out,16,(u64)data,(u64)&avail,0) != 1) return 184;
  if (out[0].filter != -8 || out[0].ident != service || out[0].fflags ||
      out[0].tag != add.tag || out[0].ext[0] != (u64)data ||
      out[0].ext[1] != 180 || avail != sizeof data - 180) return 185;
  unsigned parent = file_call(39,0,0,0,0);
  if (data[0] != 0x80001100 || data[1] != 112 || data[3] != service ||
      data[5] != 0x4c534400 || !data[7] || data[9] != 17u<<16 ||
      data[28] || data[29] != 68 || data[30] || data[38] != parent || !data[40]) return 186;
  for (unsigned i=0; i<68; ++i)
    if (((unsigned char *)(data+11))[i] != ax_plist[i]) return 187;
  // Reply through the received send right. The parent must receive this
  // before supplying a second message. The first wait has no changes.
  unsigned ack[] = {19,24,data[7],0,0,902};
  if (transfer(ack,0x11,sizeof ack,0,0)) return 198;
  // The next wait deletes the USER registration once before blocking.
  // Reapplying it on resume would return an ENOENT error event.
  user.flags = 2;
  add.flags = 0x104;
  if (changes(3,&add,1,out,16,3)) return 199;
  avail = 91;
  data[0] = 0xfeed;
  if (qos_call(3,&user,1,out,16,(u64)data,(u64)&avail,0) != 1 ||
      out[0].fflags != 0x10004004 || out[0].data != service ||
      out[0].ext[1] != 24 || avail != 91 || data[0] != 0xfeed) return 200;
  // EV_DISPATCH suppresses the queued message until re-enabled.
  if (changes(3,0,0,out,16,1)) return 188;
  add.flags = 0x104;
  avail = 91;
  data[0] = 0xfeed;
  if (qos_call(3,&add,1,out,16,(u64)data,(u64)&avail,1) != 1 ||
      out[0].fflags != 0x10004004 || out[0].data != service ||
      out[0].ext[1] != 24 || avail != 91 || data[0] != 0xfeed) return 189;
  avail = 92;
  if (qos_call(3,&add,1,out,16,1,(u64)&avail,1) != 1 ||
      out[0].fflags != 0x10004008 || out[0].ext[1] || avail != 92) return 190;
  if (qos_call(3,&add,1,(void*)1,16,(u64)data,(u64)&avail,1) != -14) return 191;
  data[23] = 0xbeef;
  if (qos_call(3,&add,1,out,16,(u64)data,(u64)&avail,1) != 1 ||
      out[0].fflags || avail || data[5] != 901 || data[8] != 1 ||
      data[16] != parent || data[23] != 0xbeef) return 192;
  if (changes(3,&add,1,out,16,1) || transfer(data,0x106,0,sizeof data,service) != 0x10004003)
    return 193;
  // A zero-fflags registration returns the receiver name without
  // consuming anything. The following mach_msg receives exactly once.
  unsigned note[] = {19,24,inbox,0,0,903};
  if (transfer(note,0x11,sizeof note,0,0) || changes(3,0,0,out,16,1) != 1 ||
      out[0].data != inbox || out[0].ident != inbox || out[0].tag != ready.tag ||
      out[0].fflags || out[0].ext[0] || out[0].ext[1] || changes(3,0,0,out,16,1) ||
      transfer(data,0x106,0,sizeof data,inbox) || data[5] != 903 ||
      transfer(data,0x106,0,sizeof data,inbox) != 0x10004003) return 206;
  if (file_call(372,0,0,0,0) != worker_tid || mach(-27,0,0) != saved_port) return 207;
  return 37;
}

static unsigned queue_member_rpc(unsigned id, unsigned reply, unsigned member, unsigned set) {
  unsigned m[11] = {0x1513,40,mach(-28,0,0),reply,0,id,0,1,member,set};
  if (transfer(m,3,40,44,reply) || m[5] != id+100 || m[1] != 36) return ~0u;
  return m[8];
}

static int queue_peer(void) {
  unsigned service=0, reply=mach(-26,0,0), idle=mach(-26,0,0), status=0;
  unsigned set = 0, port = mach(-26,0,0), task = mach(-28,0,0);
  if (port_call(-16,3,(u64)&set,0) || !set ||
      queue_member_rpc(3226,reply,2,set) != 15 || queue_member_rpc(3226,reply,8,set) != 15 ||
      queue_member_rpc(3226,reply,task,set) != 17 || queue_member_rpc(3226,reply,idle,set) ||
      queue_member_rpc(3226,reply,port,set) || queue_member_rpc(3226,reply,port,set) != 11) return 209;
  unsigned scratch[32];
  if (transfer(scratch,0x106,0,sizeof scratch,task) != 0x10004002 ||
      transfer(scratch,0x106,0,sizeof scratch,2) != 0x10004002 ||
      transfer(scratch,0x106,0,sizeof scratch,set) != 0x10004003) return 210;
  long child = launch_stage("@");
  if (child <= 0 || file_call(7,child,(u64)&status,1,0)) return status ? status>>8 : 194;
  if (service_call(bootstrap(),reply,404,service_name,108,&service)) return 195;
  unsigned msg[28] = {0x80000013,112,service,0,0,0x4c534400,1,port,0,20u<<16,68};
  for (unsigned i=0; i<68; ++i) ((unsigned char *)(msg+11))[i] = ax_plist[i];
  unsigned second[] = {19,24,service,0,0,901};
  unsigned ack[32];
  if (transfer(msg,0x11,sizeof msg,0,0) ||
      timed_transfer(ack,0x03000106,0,sizeof ack,set,1000) || ack[3] != port ||
      ack[5] != 902 || ack[16] != child ||
      file_call(7,child,0,1,0) || transfer(second,0x11,sizeof second,0,0)) return 196;
  if (file_call(7,child,(u64)&status,0,0) != child || !status) return 197;
  if (status != 37*256) return status>>8;
  if (file_call(-21,task,port,port,20)) return 211;
  unsigned note[] = {19,24,port,0,0,904};
  if (transfer(note,0x11,sizeof note,0,0) || queue_member_rpc(3227,reply,port,set) ||
      queue_member_rpc(3227,reply,port,set) != 12 ||
      transfer(scratch,0x106,0,sizeof scratch,set) != 0x10004003 ||
      queue_member_rpc(3226,reply,port,set)) return 212;
  if (transfer(scratch,0x106,0,16,set) != 0x10004004 || scratch[1] != 24 ||
      transfer((void *)1,0x106,0,sizeof scratch,set) != 0x10004008 ||
      transfer(scratch,0x106,0,sizeof scratch,set) || scratch[3] != port || scratch[5] != 904 ||
      transfer(scratch,0x106,0,sizeof scratch,port) != 0x10004003) return 213;
  return 37;
}
