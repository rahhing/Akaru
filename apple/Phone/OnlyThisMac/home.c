#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>

__attribute__((constructor)) static void move_in(void) {
    const char *home = getenv("HOME");
    const char *name = getenv("AKARU_HOME");
    char path[PATH_MAX];

    if (home == NULL || name == NULL) {
        return;
    }

    if (name[0] == '/') {
        snprintf(path, sizeof path, "%s", name);
    } else {
        snprintf(path, sizeof path, "%s/tmp/%s", home, name);
    }

    mkdir(path, 0700);
    setenv("HOME", path, 1);
}
