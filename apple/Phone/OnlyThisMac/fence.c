#include <errno.h>
#include <netdb.h>
#include <netinet/in.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>

#define INSTEAD_OF(theirs, mine)                                                       \
    __attribute__((used, section("__DATA,__interpose"))) static const void *const      \
        swap_##theirs[] = {(const void *)mine, (const void *)theirs}

static int is_here(const struct sockaddr *address) {
    if (address == NULL) {
        return 1;
    }

    if (address->sa_family == AF_INET) {
        const struct sockaddr_in *place = (const struct sockaddr_in *)address;

        return ntohl(place->sin_addr.s_addr) >> 24 == IN_LOOPBACKNET;
    }

    if (address->sa_family == AF_INET6) {
        const struct in6_addr *place = &((const struct sockaddr_in6 *)address)->sin6_addr;

        return IN6_IS_ADDR_LOOPBACK(place) ||
               (IN6_IS_ADDR_V4MAPPED(place) && place->s6_addr[12] == IN_LOOPBACKNET);
    }

    return 1;
}

static int refuse(void) {
    errno = ENETUNREACH;

    return -1;
}

static int fenced_connect(int socket, const struct sockaddr *address, socklen_t length) {
    return is_here(address) ? connect(socket, address, length) : refuse();
}

static int fenced_connectx(int socket, const sa_endpoints_t *ends, sae_associd_t association,
                           unsigned int flags, const struct iovec *parts, unsigned int count,
                           size_t *sent, sae_connid_t *connection) {
    return ends == NULL || is_here(ends->sae_dstaddr)
               ? connectx(socket, ends, association, flags, parts, count, sent, connection)
               : refuse();
}

static ssize_t fenced_sendto(int socket, const void *bytes, size_t length, int flags,
                             const struct sockaddr *address, socklen_t address_length) {
    return is_here(address) ? sendto(socket, bytes, length, flags, address, address_length)
                            : refuse();
}

static ssize_t fenced_sendmsg(int socket, const struct msghdr *message, int flags) {
    return message == NULL || is_here(message->msg_name) ? sendmsg(socket, message, flags)
                                                         : refuse();
}

static int fenced_getaddrinfo(const char *name, const char *service, const struct addrinfo *hints,
                              struct addrinfo **found) {
    struct addrinfo numeric = {0};

    if (name == NULL || strcmp(name, "localhost") == 0) {
        return getaddrinfo(name, service, hints, found);
    }

    if (hints != NULL) {
        numeric = *hints;
    }
    numeric.ai_flags |= AI_NUMERICHOST;

    return getaddrinfo(name, service, &numeric, found);
}

INSTEAD_OF(connect, fenced_connect);
INSTEAD_OF(connectx, fenced_connectx);
INSTEAD_OF(sendto, fenced_sendto);
INSTEAD_OF(sendmsg, fenced_sendmsg);
INSTEAD_OF(getaddrinfo, fenced_getaddrinfo);
