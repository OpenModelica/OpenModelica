// The configuration of libzmq for FreeBSD, which the zeromq-src crate lacks.
#pragma once
#define ZMQ_IOTHREAD_POLLER_USE_KQUEUE 1
#define ZMQ_POLL_BASED_ON_POLL 1
#define ZMQ_CACHELINE_SIZE 64
#define ZMQ_HAVE_UIO 1
#define ZMQ_HAVE_IPC 1
#define ZMQ_HAVE_IFADDRS 1
#define ZMQ_HAVE_SOCK_CLOEXEC 1
#define ZMQ_HAVE_O_CLOEXEC 1
#define ZMQ_HAVE_SO_KEEPALIVE 1
#define ZMQ_HAVE_STRLCPY 1
#define HAVE_POSIX_MEMALIGN 1
#define HAVE_FORK 1
#define HAVE_CLOCK_GETTIME 1
#define HAVE_STRNLEN 1
