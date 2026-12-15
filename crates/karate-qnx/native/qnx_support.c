#include "qnx_support.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include <devctl.h>
#include <sys/dispatch.h>
#include <sys/iofunc.h>
#include <sys/neutrino.h>
#include <sys/resmgr.h>
#include <sys/siginfo.h>
#include <sys/stat.h>
#include <sys/syspage.h>

#include "karate_devctl.h"

_Static_assert(sizeof(struct karate_status) == KARATE_STATUS_BYTES, "status size");
_Static_assert(sizeof(struct karate_metrics) == KARATE_METRICS_BYTES, "metrics size");
_Static_assert(sizeof(struct karate_sample) == KARATE_SAMPLE_BYTES, "sample size");
_Static_assert(offsetof(struct karate_shared, metrics) == 56, "metrics offset");
_Static_assert(offsetof(struct karate_shared, sample) == 128, "sample offset");
_Static_assert(offsetof(struct karate_shared, line_len) == 212, "line offset");
_Static_assert(sizeof(struct karate_shared) == KARATE_SHARED_BYTES, "shared size");

static pthread_mutex_t g_mu;
static struct karate_shared g_snap;
static char g_insight[KARATE_INSIGHT_CAP];
static int g_cmd_pending;
static int g_cmd_kind;
static int g_cmd_value;
static volatile int g_resmgr_ready;

int karate_runtime_init(void) {
    pthread_mutexattr_t attr;
    if (pthread_mutexattr_init(&attr) != 0) {
        return -1;
    }
    /* The RT thread and the resource manager share one snapshot.
     * Priority inheritance boosts the resource-manager thread if the
     * higher-priority control thread blocks on this lock. */
    if (pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_INHERIT) != 0) {
        pthread_mutexattr_destroy(&attr);
        return -1;
    }
    int rc = pthread_mutex_init(&g_mu, &attr);
    pthread_mutexattr_destroy(&attr);
    return rc == 0 ? 0 : -1;
}

int karate_channel_create(void) {
    /* Fixed priority: timer pulses wake the thread without a client
     * being able to raise it. SchedSet owns the priority. */
    return ChannelCreate(_NTO_CHF_FIXED_PRIORITY);
}

int karate_connect(int chid) {
    return ConnectAttach(0, 0, chid, _NTO_SIDE_CHANNEL, 0);
}

int karate_arm_periodic(int coid, int priority, int code, int64_t period_ns) {
    struct sigevent event;
    timer_t timer_id;
    struct itimerspec spec;

    SIGEV_PULSE_INIT(&event, coid, priority, code, 0);
    if (timer_create(CLOCK_MONOTONIC, &event, &timer_id) == -1) {
        return -1;
    }
    memset(&spec, 0, sizeof spec);
    spec.it_value.tv_sec = period_ns / 1000000000LL;
    spec.it_value.tv_nsec = period_ns % 1000000000LL;
    spec.it_interval = spec.it_value;
    if (timer_settime(timer_id, 0, &spec, NULL) == -1) {
        return -1;
    }
    return 0;
}

int karate_recv(int chid, int *code, int *value) {
    struct _pulse pulse;
    if (MsgReceivePulse(chid, &pulse, sizeof pulse, NULL) == -1) {
        return -1;
    }
    *code = pulse.code;
    *value = pulse.value.sival_int;
    return 0;
}

int karate_set_priority(int priority) {
    struct sched_param param;
    memset(&param, 0, sizeof param);
    param.sched_priority = priority;
    if (SchedSet(0, 0, SCHED_FIFO, &param) == -1) {
        return -1;
    }
    return 0;
}

uint64_t karate_cycles_per_sec(void) {
    return SYSPAGE_ENTRY(qtime)->cycles_per_sec;
}

uint64_t karate_clock_cycles(void) {
    return ClockCycles();
}

static void snap_check(size_t n) {
    if (n != sizeof g_snap) {
        fprintf(stderr, "karate snapshot size %zu != %zu\n", n, sizeof g_snap);
        abort();
    }
}

void karate_snap_store(const void *bytes, size_t n) {
    snap_check(n);
    pthread_mutex_lock(&g_mu);
    memcpy(&g_snap, bytes, n);
    pthread_mutex_unlock(&g_mu);
}

void karate_snap_load(void *bytes, size_t n) {
    snap_check(n);
    pthread_mutex_lock(&g_mu);
    memcpy(bytes, &g_snap, n);
    pthread_mutex_unlock(&g_mu);
}

void karate_post_command(int kind, int value) {
    pthread_mutex_lock(&g_mu);
    g_cmd_kind = kind;
    g_cmd_value = value;
    g_cmd_pending = 1;
    pthread_mutex_unlock(&g_mu);
}

void karate_insight_store(const void *bytes, size_t n) {
    if (n >= KARATE_INSIGHT_CAP) {
        n = KARATE_INSIGHT_CAP - 1;
    }
    pthread_mutex_lock(&g_mu);
    memset(g_insight, 0, sizeof g_insight);
    memcpy(g_insight, bytes, n);
    pthread_mutex_unlock(&g_mu);
}

int karate_take_command(int *kind, int *value) {
    int pending;
    pthread_mutex_lock(&g_mu);
    pending = g_cmd_pending;
    if (pending) {
        *kind = g_cmd_kind;
        *value = g_cmd_value;
        g_cmd_pending = 0;
    }
    pthread_mutex_unlock(&g_mu);
    return pending;
}

static void copy_line(char *buf, size_t cap, size_t *out) {
    size_t n;
    pthread_mutex_lock(&g_mu);
    n = g_snap.line_len;
    if (n > sizeof g_snap.line) {
        n = sizeof g_snap.line;
    }
    if (n > cap) {
        n = cap;
    }
    memcpy(buf, g_snap.line, n);
    pthread_mutex_unlock(&g_mu);
    *out = n;
}

static int io_read(resmgr_context_t *ctp, io_read_t *msg, iofunc_ocb_t *ocb) {
    char buf[KARATE_LINE_CAP];
    size_t n = 0;
    size_t off;
    size_t left;
    int status;

    status = iofunc_read_verify(ctp, msg, ocb, NULL);
    if (status != EOK) {
        return status;
    }
    if ((msg->i.xtype & _IO_XTYPE_MASK) != _IO_XTYPE_NONE) {
        return ENOSYS;
    }
    copy_line(buf, sizeof buf, &n);
    if (ocb->offset < 0) {
        return EINVAL;
    }
    off = (size_t)ocb->offset;
    if (off >= n) {
        _IO_SET_READ_NBYTES(ctp, 0);
        return _RESMGR_NPARTS(0);
    }
    left = n - off;
    if (left > msg->i.nbytes) {
        left = msg->i.nbytes;
    }
    ocb->offset += (off_t)left;
    MsgReply(ctp->rcvid, (long)left, buf + off, left);
    return _RESMGR_NOREPLY;
}

static int load_payload(unsigned dcmd, void *dst, unsigned *nbytes) {
    pthread_mutex_lock(&g_mu);
    switch (dcmd) {
    case KARATE_DCMD_GET_STATUS:
        memcpy(dst, &g_snap.status, sizeof g_snap.status);
        *nbytes = sizeof g_snap.status;
        break;
    case KARATE_DCMD_GET_METRICS:
        memcpy(dst, &g_snap.metrics, sizeof g_snap.metrics);
        *nbytes = sizeof g_snap.metrics;
        break;
    case KARATE_DCMD_GET_SAMPLE:
        memcpy(dst, &g_snap.sample, sizeof g_snap.sample);
        *nbytes = sizeof g_snap.sample;
        break;
    case KARATE_DCMD_GET_INSIGHT:
        memcpy(dst, g_insight, KARATE_INSIGHT_CAP);
        *nbytes = KARATE_INSIGHT_CAP;
        break;
    default:
        pthread_mutex_unlock(&g_mu);
        return ENOSYS;
    }
    pthread_mutex_unlock(&g_mu);
    return EOK;
}

static int io_devctl(resmgr_context_t *ctp, io_devctl_t *msg, iofunc_ocb_t *ocb) {
    struct _io_devctl_reply *reply = (struct _io_devctl_reply *)ctp->msg;
    int sts;
    int dcmd;
    size_t payload_size = 0;
    int32_t in_value = 0;
    unsigned nbytes = 0;
    unsigned char payload[KARATE_INSIGHT_CAP];
    int can_read;
    int can_write;

    if ((sts = iofunc_devctl_default(ctp, msg, ocb)) != _RESMGR_DEFAULT) {
        return sts;
    }

    dcmd = msg->i.dcmd;
    if (ctp->size > sizeof msg->i) {
        payload_size = ctp->size - sizeof msg->i;
    }
    if (payload_size >= sizeof in_value) {
        memcpy(&in_value, _IO_INPUT_PAYLOAD(msg), sizeof in_value);
    }

    can_read = (ocb->ioflag & _IO_FLAG_RD) != 0;
    can_write = (ocb->ioflag & _IO_FLAG_WR) != 0;

    switch (dcmd) {
    case KARATE_DCMD_GET_STATUS:
    case KARATE_DCMD_GET_METRICS:
    case KARATE_DCMD_GET_SAMPLE:
    case KARATE_DCMD_GET_INSIGHT:
        if (!can_read) {
            return EPERM;
        }
        sts = load_payload((unsigned)dcmd, payload, &nbytes);
        if (sts != EOK) {
            return sts;
        }
        if (ctp->info.dstmsglen < sizeof(*reply) + nbytes) {
            return EINVAL;
        }
        break;
    case KARATE_DCMD_SET_SETPOINT:
    case KARATE_DCMD_INJECT_FAULT:
        if (!can_write) {
            return EPERM;
        }
        if (payload_size < sizeof in_value) {
            return EBADMSG;
        }
        if (dcmd == KARATE_DCMD_SET_SETPOINT) {
            karate_post_command(KARATE_CMD_SETPOINT, in_value);
        } else {
            karate_post_command(KARATE_CMD_FAULT, in_value);
        }
        break;
    case KARATE_DCMD_RESET:
        if (!can_write) {
            return EPERM;
        }
        karate_post_command(KARATE_CMD_RESET, 0);
        break;
    default:
        return ENOSYS;
    }

    memset(reply, 0, sizeof *reply);
    if (nbytes > 0) {
        memcpy(_IO_OUTPUT_PAYLOAD(*reply), payload, nbytes);
    }
    SETIOV(ctp->iov, reply, sizeof *reply + nbytes);
    return _RESMGR_NPARTS(1);
}

int karate_resmgr_ready(void) {
    return g_resmgr_ready;
}

int karate_resmgr_run(const char *path, int priority) {
    dispatch_t *dpp;
    resmgr_attr_t resmgr_attr;
    resmgr_connect_funcs_t connect_funcs;
    resmgr_io_funcs_t io_funcs;
    iofunc_attr_t attr;
    dispatch_context_t *ctp;

    if (karate_set_priority(priority) != 0) {
        perror("karate resmgr SchedSet");
        g_resmgr_ready = -1;
        return -1;
    }

    dpp = dispatch_create();
    if (dpp == NULL) {
        perror("dispatch_create");
        g_resmgr_ready = -1;
        return -1;
    }

    memset(&resmgr_attr, 0, sizeof resmgr_attr);
    resmgr_attr.nparts_max = 1;
    resmgr_attr.msg_max_size = 2048;

    iofunc_func_init(_RESMGR_CONNECT_NFUNCS, &connect_funcs, _RESMGR_IO_NFUNCS, &io_funcs);
    io_funcs.read = io_read;
    io_funcs.devctl = io_devctl;
    iofunc_attr_init(&attr, S_IFCHR | 0666, NULL, NULL);

    if (resmgr_attach(dpp, &resmgr_attr, path, _FTYPE_ANY, 0, &connect_funcs, &io_funcs, &attr) == -1) {
        perror("resmgr_attach");
        g_resmgr_ready = -1;
        return -1;
    }

    ctp = dispatch_context_alloc(dpp);
    if (ctp == NULL) {
        perror("dispatch_context_alloc");
        g_resmgr_ready = -1;
        return -1;
    }

    fprintf(stderr, "serving %s\n", path);
    g_resmgr_ready = 1;

    for (;;) {
        if ((ctp = dispatch_block(ctp)) == NULL) {
            if (errno == EINTR) {
                continue;
            }
            perror("dispatch_block");
            return -1;
        }
        dispatch_handler(ctp);
    }
}

int karate_client_open(const char *path) {
    return open(path, O_RDWR);
}

int karate_client_close(int fd) {
    return close(fd);
}

int karate_client_read(int fd, void *buf, size_t n) {
    return (int)read(fd, buf, n);
}

int karate_client_call(int fd, unsigned dcmd, void *buf, size_t n) {
    return devctl(fd, (int)dcmd, buf, n, NULL);
}

int karate_last_errno(void) {
    return errno;
}
