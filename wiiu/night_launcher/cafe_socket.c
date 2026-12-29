// CafeOS High-Throughput TCP Socket Wrapper for Horizon Night Launcher.
//
// Intercepts BSD `connect()` via `-Wl,--wrap=connect` so EVERY outbound
// `std::net::TcpStream` (including `ureq` HTTPS downloads) sets:
//   1. `SO_WINSCALE = 1` BEFORE `connect()` so the TCP SYN packet advertises
//      RFC 1323 Window Scaling on CafeOS `nsysnet` (otherwise window is capped at 64 KiB).
//   2. `SO_RCVBUF` to 256 KiB (falling back gracefully to 128 KiB -> 64 KiB if clamped).
//   3. `TCP_NODELAY = 1` to eliminate Nagle delays on TLS/HTTP control frames.
//
// Intentionally avoids `somemopt`/`SO_RUSRBUF` user-allocated pools so Aroma RPX
// chain-loading never leaks or double-frees socket pool memory across app transitions.

#include <coreinit/debug.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stddef.h>
#include <sys/socket.h>

extern int __real_connect(int sockfd, const struct sockaddr *addr, socklen_t addrlen);

static int s_logged_tuning = 0;

int __wrap_connect(int sockfd, const struct sockaddr *addr, socklen_t addrlen) {
    if (sockfd >= 0 && addr != NULL && addr->sa_family == AF_INET) {
        int is_stream = 1;
#ifdef SO_TYPE
        int stype = 0;
        socklen_t slen = (socklen_t)sizeof(stype);
        if (getsockopt(sockfd, SOL_SOCKET, SO_TYPE, &stype, &slen) == 0 && stype != SOCK_STREAM) {
            is_stream = 0;
        }
#endif
        if (is_stream) {
            int winscale = 1;
            int ws_rc = -1;
#ifdef SO_WINSCALE
            ws_rc = setsockopt(sockfd, SOL_SOCKET, SO_WINSCALE, &winscale, (socklen_t)sizeof(winscale));
#endif
            static const int rcvbuf_candidates[] = { 262144, 131072, 65536 };
            int applied_rcvbuf = 0;
            for (size_t i = 0; i < sizeof(rcvbuf_candidates) / sizeof(rcvbuf_candidates[0]); ++i) {
                int sz = rcvbuf_candidates[i];
                if (setsockopt(sockfd, SOL_SOCKET, SO_RCVBUF, &sz, (socklen_t)sizeof(sz)) == 0) {
                    applied_rcvbuf = sz;
                    break;
                }
            }

            int nodelay = 1;
            int nd_rc = setsockopt(sockfd, IPPROTO_TCP, TCP_NODELAY, &nodelay, (socklen_t)sizeof(nodelay));

            if (!s_logged_tuning) {
                s_logged_tuning = 1;
                OSReport(
                    "Horizon Night: Cafe TCP socket tuned (SO_WINSCALE rc=%d, SO_RCVBUF=%d, TCP_NODELAY rc=%d)\n",
                    ws_rc,
                    applied_rcvbuf,
                    nd_rc);
            }
        }
    }
    return __real_connect(sockfd, addr, addrlen);
}
