// Supply the complete sd-login surface locally. No login session, display,
// credentials or host environment are needed.
#include <assert.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <systemd/sd-login.h>
#include <unistd.h>

static const char *imported, *expected_seat = "seat0";
static int pid_result, display_result, active = 1, remote, owner = 1000, seat_result;
static unsigned display_queries;

static const char *test_env(const char *key) {
    if (!strcmp(key, "XDG_SESSION_ID"))
        return imported;
    assert(!strcmp(key, "XDG_SEAT"));
    return expected_seat;
}

#define getenv test_env
#define getuid() 1000u
#include "session.c"

int sd_pid_get_session(pid_t pid, char **out) {
    assert(pid == 0);
    if (pid_result == 0)
        *out = strdup("pid-session");
    return pid_result;
}

int sd_uid_get_display(uid_t uid, char **out) {
    assert(uid == 1000);
    ++display_queries;
    if (display_result == 0)
        *out = strdup("display");
    return display_result;
}

int sd_session_get_uid(const char *session, uid_t *uid) {
    if (!strcmp(session, "stale"))
        return -ENOENT;
    *uid = owner;
    return 0;
}

int sd_session_is_remote(const char *session) {
    assert(session);
    return remote;
}

int sd_session_is_active(const char *session) {
    assert(session);
    return active;
}

int sd_session_get_seat(const char *session, char **out) {
    assert(session);
    if (!seat_result)
        *out = strdup("seat0");
    return seat_result;
}

static void check(const char *expected, unsigned displays) {
    display_queries = 0;
    char *session = tessera_auth_session();
    assert(expected ? session && !strcmp(session, expected) : !session);
    assert(display_queries == displays);
    free(session);
}

int main(void) {
    imported = "greeter";
    check("pid-session", 0); // An environment hint cannot override a kernel binding.
    pid_result = -EIO;
    check(NULL, 0);
    pid_result = -ENODATA;
    check("greeter", 0);
    imported = "stale";
    check(NULL, 0);
    imported = NULL;
    check("display", 1);
    display_result = -ENODATA;
    check(NULL, 1);
    display_result = 0;
    pid_result = -EACCES;
    check(NULL, 0);

    pid_result = 0;
    owner = 1001;
    check(NULL, 0);
    owner = 1000;
    remote = 1;
    check(NULL, 0);
    remote = -EIO;
    check(NULL, 0);
    remote = 0;
    active = 0;
    check(NULL, 0);
    active = -ENOENT;
    check(NULL, 0);
    active = 1;
    expected_seat = "seat1";
    check(NULL, 0);
    expected_seat = NULL;
    check("pid-session", 0);
    seat_result = -ENODATA;
    check(NULL, 0);
    return 0;
}
