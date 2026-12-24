#include <errno.h>
#include <ifaddrs.h>
#include <netdb.h>
#include <netinet/in.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>

#define INSTEAD_OF(theirs, mine)                                                       \
    __attribute__((used, section("__DATA,__interpose"))) static const void *const      \
        swap_##theirs[] = {(const void *)mine, (const void *)theirs}

static struct in6_addr place_of(const struct sockaddr *address) {
    struct in6_addr place = IN6ADDR_ANY_INIT;

    if (address->sa_family == AF_INET6) {
        return ((const struct sockaddr_in6 *)address)->sin6_addr;
    }

    place.s6_addr[10] = place.s6_addr[11] = 0xff;
    memcpy(&place.s6_addr[12], &((const struct sockaddr_in *)address)->sin_addr, 4);

    return place;
}

static int is_of_a_network(const struct sockaddr *address) {
    return address != NULL && (address->sa_family == AF_INET || address->sa_family == AF_INET6);
}

static int is_own(const struct in6_addr *place) {
    struct ifaddrs *owned;
    int found = 0;

    if (getifaddrs(&owned) != 0) {
        return 0;
    }

    for (const struct ifaddrs *next = owned; next != NULL && !found; next = next->ifa_next) {
        if (is_of_a_network(next->ifa_addr)) {
            const struct in6_addr own = place_of(next->ifa_addr);

            found = IN6_ARE_ADDR_EQUAL(&own, place);
        }
    }

    freeifaddrs(owned);

    return found;
}

static int is_here(const struct sockaddr *address) {
    if (!is_of_a_network(address)) {
        return 1;
    }

    const struct in6_addr place = place_of(address);

    return IN6_IS_ADDR_LOOPBACK(&place) ||
           (IN6_IS_ADDR_V4MAPPED(&place) && place.s6_addr[12] == IN_LOOPBACKNET) ||
           is_own(&place);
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
