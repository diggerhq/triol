// A checked-in listener blocks before the launcher can send. EV_DELETE
// must be committed only once, even if another task retries the wait.
static u64 queue_ticks(void);
static int readiness_only;
static int drain_listener(unsigned service);
static int queue_listener(void) {
  unsigned service = 0, reply = mach(-26,0,0);
  if (service_call(bootstrap(),reply,402,service_name,72,&service)) return 181;
  if (file_call(372,0,0,0,0) != worker_tid || new_queue() != 3) return 182;
  if (readiness_only) return drain_listener(service);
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
  // Main has retired and the peer is in wait4. A registered timer must
  // resume this worker's spent changelist without another sender.
  unsigned timer=mach(-91,0,0);
  u64 hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  u64 due=queue_ticks()+hz/100;
  struct event_qos alarm={.ident=timer,.filter=-8,.flags=0x385,.tag=88,
                          .fflags=0x0700020e};
  avail=116;
  if (!timer || mach(-93,timer,due) ||
      qos_call(3,&alarm,1,out,16,(u64)data,(u64)&avail,0)!=1 ||
      queue_ticks()<due || out[0].ident!=timer || out[0].tag!=88 ||
      out[0].fflags || out[0].ext[1]!=116 || avail || data[3]!=timer ||
      transfer(data,0x07000906,0,sizeof data,timer)!=0x10004003 ||
      mach(-92,timer,0)) return 250;
  return 37;
}

static unsigned queue_member_rpc(unsigned id, unsigned reply, unsigned member, unsigned set) {
  unsigned m[11] = {0x1513,40,mach(-28,0,0),reply,0,id,0,1,member,set};
  if (transfer(m,3,40,44,reply) || m[5] != id+100 || m[1] != 36) return ~0u;
  return m[8];
}

static unsigned port4(long, u64, u64, u64, u64);
static u64 queue_ticks(void) {
  u64 now;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(now));
  return now;
}

static int queue_timers(unsigned set, unsigned reply) {
  const unsigned poll=0x07000906, timeout=0x10004003;
  unsigned timer=mach(-91,0,0), m[32];
  u64 hz, cancelled=0;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  if (!timer || queue_member_rpc(3226,reply,timer,set) ||
      mach(-93,timer,~0ul) || timed_transfer(m,poll,0,sizeof m,set,2)!=timeout ||
      mach(-94,timer,(u64)&cancelled) || cancelled!=~0ul ||
      transfer(m,poll,0,sizeof m,set)!=timeout) return 231;
  u64 due=queue_ticks()+hz/200;
  m[29]=0xabc;
  if (mach(-93,timer,due)) return 237;
  unsigned rc=timed_transfer(m,0x07000806,0,sizeof m,set,~0u);
  if (rc) return 232;
  if (queue_ticks()<due) return 238;
  if (m[0]!=0x1100) return 239;
  if (m[1]!=48 || m[3]!=timer) return 240;
  if (m[5] || m[12] || m[13]!=68 || m[14] || m[15] || m[16]!=1) return 241;
  if (m[29]!=0xabc) return 242;
  if (transfer(m,poll,0,sizeof m,set)!=timeout) return 243;
  for (int i=17;i<29;i++) if (m[i]) return 233;
  // Expired before cancellation. Neither failed receive commits the sequence.
  m[1]=0;
  if (mach(-93,timer,1) || mach(-94,timer,(u64)&cancelled) || cancelled ||
      transfer(m,poll,0,115,set)!=0x10004004 || m[1]!=48 ||
      transfer((void*)1,poll,0,sizeof m,set)!=0x10004008 ||
      transfer(m,poll,0,sizeof m,set) || m[14]!=1 ||
      transfer(m,poll,0,sizeof m,timer)!=timeout) return 234;
  due=queue_ticks()+hz/200;
  if (mach(-93,timer,due) || timed_transfer(m,0x03000106,0,sizeof m,set,500) ||
      queue_ticks()<due || m[13]!=52 || m[14]!=2 || m[16]!=1 ||
      mach(-92,timer,0) || transfer(m,poll,0,sizeof m,timer)!=0x10004002) return 235;
  timer=mach(-91,0,0);
  long fd=new_queue();
  struct event_qos add={.ident=timer,.filter=-8,.flags=0x385,.tag=77}, out;
  if (!timer || fd<0 || changes(fd,&add,1,&out,1,3) ||
      mach(-93,timer,~0ul) || mach(-94,timer,(u64)&cancelled) ||
      changes(fd,0,0,&out,1,1)) return 245;
  due=queue_ticks()+hz/200;
  if (mach(-93,timer,due) || changes(fd,0,0,&out,1,0)!=1 ||
      queue_ticks()<due || out.ident!=timer || out.data!=timer ||
      transfer(m,poll,0,sizeof m,timer) || m[3]!=timer ||
      transfer(m,poll,0,sizeof m,timer)!=timeout) return 246;
  add.flags=0x102;
  if (changes(fd,&add,1,0,0,0)) return 247;
  add.flags=0x385;
  add.fflags=0x0700020e;
  u64 avail=115;
  if (mach(-93,timer,1) ||
      qos_call(fd,&add,1,&out,1,(u64)m,(u64)&avail,1)!=1 ||
      out.fflags!=0x10004004 || out.ext[1]!=48 || avail!=115) return 248;
  add.flags=0x104;
  avail=116;
  if (qos_call(fd,&add,1,&out,1,1,(u64)&avail,1)!=1 ||
      out.fflags!=0x10004008 || avail!=116 ||
      qos_call(fd,&add,1,&out,1,(u64)m,(u64)&avail,1)!=1 ||
      out.fflags || out.ext[1]!=116 || avail || m[3]!=timer ||
      m[13]!=68 || m[14]!=1 || m[16]!=1 ||
      transfer(m,poll,0,sizeof m,timer)!=timeout ||
      file_call(6,fd,0,0,0) || mach(-92,timer,0)) return 249;
  return 0;
}

static int queue_peer(void) {
  unsigned service=0, reply=mach(-26,0,0), idle=mach(-26,0,0), status=0;
  const u64 guard = 0x12010e420ul;
  struct { unsigned flags, limit; u64 reserved[2]; } opts = {0x31,0,{0,0}};
  unsigned type, set = 0, port = 2, task = mach(-28,0,0);
  if (port_call(-16,3,(u64)&set,0) || !set ||
      port4(-24,task,(u64)&opts,guard,(u64)&port) ||
      port4(-76,task,port,(u64)&type,0) || type != 0x30000 ||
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

  unsigned note[] = {19,24,port,0,0,904};
  if (transfer(note,0x11,sizeof note,0,0) ||
      port4(-25,task,port,-1,guard^(1ul<<40)) != 4 ||
      queue_member_rpc(3226,reply,port,set) != 11 || queue_member_rpc(3227,reply,port,set) ||
      queue_member_rpc(3227,reply,port,set) != 12 ||
      transfer(scratch,0x106,0,sizeof scratch,set) != 0x10004003 ||
      queue_member_rpc(3226,reply,port,set)) return 212;
  if (transfer(scratch,0x106,0,16,set) != 0x10004004 || scratch[1] != 24 ||
      transfer((void *)1,0x106,0,sizeof scratch,set) != 0x10004008 ||
      transfer(scratch,0x106,0,sizeof scratch,set) || scratch[3] != port || scratch[5] != 904 ||
      transfer(scratch,0x106,0,sizeof scratch,port) != 0x10004003) return 213;
  int error=queue_timers(set,reply);
  if (error) return error;
  if (transfer(note,0x11,sizeof note,0,0) ||
      transfer(scratch,0x07000906,0,sizeof scratch,set) || scratch[3]!=port ||
      scratch[5]!=904 || scratch[7]!=68 || scratch[19]!=(unsigned)guard ||
      scratch[20]!=guard>>32) return 236;
  // CF polls its main dispatch port directly before waiting on the set.
  unsigned direct[768];
  direct[0]=0xfeed;
  direct[23]=0xbeef;
  if (transfer(direct,0x07000906,0,0xc00,port)!=0x10004003 || direct[0]!=0xfeed ||
      transfer(note,0x11,sizeof note,0,0) ||
      transfer(direct,0x07000906,0,91,port)!=0x10004004 || direct[1]!=24 ||
      transfer((void*)1,0x07000906,0,0xc00,port)!=0x10004008 ||
      transfer(direct,0x07000906,0,0xc00,port) || direct[1]!=24 ||
      direct[3]!=port || direct[5]!=904 || direct[7]!=68 || direct[8]!=3 ||
      direct[16]!=current_pid() || direct[19]!=(unsigned)guard ||
      direct[20]!=guard>>32 || direct[21] || direct[22] || direct[23]!=0xbeef ||
      transfer(direct,0x07000906,0,0xc00,port)!=0x10004003) return 244;
  if (port4(-25,task,port,-1,guard) || queue_member_rpc(3226,reply,port,set) != 15 ||
      transfer(scratch,0x106,0,sizeof scratch,set) != 0x10004003) return 214;
  return 37;
}
