// logind is consulted here, never in the compositor or on its frame thread.
#include <systemd/sd-login.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

// A systemd --user service need not itself be a member of a login session.
// Prefer the kernel-associated session, then the greeter's imported ID, then
// logind's designated display. Never substitute a UID-wide subject or pick a
// random session from a list. A stale explicit choice fails closed.
char *tessera_auth_session(void) {
    char *session = NULL, *seat = NULL;
    uid_t owner;
    const char *imported = getenv("XDG_SESSION_ID");
    const char *expected_seat = getenv("XDG_SEAT");
    int result = sd_pid_get_session(0, &session);
    // Only ENODATA means this process lives outside a session. An operational
    // error gives us no authority to select a different session.
    if (result == -ENODATA) {
        if (imported && *imported)
            session = strdup(imported);
        else if (sd_uid_get_display(getuid(), &session) < 0)
            return NULL;
    } else if (result < 0) {
        return NULL;
    }
    if (!session || !*session || sd_session_get_uid(session, &owner) < 0 || owner != getuid() ||
        sd_session_is_remote(session) != 0 || sd_session_is_active(session) != 1 ||
        sd_session_get_seat(session, &seat) < 0 || !seat || !*seat ||
        (expected_seat && *expected_seat && strcmp(expected_seat, seat) != 0)) {
        free(session);
        session = NULL;
    }
    free(seat);
    return session;
}
