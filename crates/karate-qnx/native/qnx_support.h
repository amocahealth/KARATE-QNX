#ifndef KARATE_QNX_SUPPORT_H
#define KARATE_QNX_SUPPORT_H

#include <stddef.h>
#include <stdint.h>

int karate_runtime_init(void);
int karate_channel_create(void);
int karate_connect(int chid);
int karate_arm_periodic(int coid, int priority, int code, int64_t period_ns);
int karate_recv(int chid, int *code, int *value);
int karate_set_priority(int priority);
uint64_t karate_cycles_per_sec(void);
uint64_t karate_clock_cycles(void);
void karate_snap_store(const void *bytes, size_t n);
void karate_snap_load(void *bytes, size_t n);
void karate_post_command(int kind, int value);
int karate_take_command(int *kind, int *value);
void karate_insight_store(const void *bytes, size_t n);
int karate_resmgr_ready(void);
int karate_resmgr_run(const char *path, int priority);
int karate_client_open(const char *path);
int karate_client_close(int fd);
int karate_client_read(int fd, void *buf, size_t n);
int karate_client_call(int fd, unsigned dcmd, void *buf, size_t n);
int karate_last_errno(void);

#endif
