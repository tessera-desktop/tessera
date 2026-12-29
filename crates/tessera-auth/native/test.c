// Replace the helper-facing entry points only. Construct the actual
// listener, session and cancellation sources and emit real GObject signals.
#define POLKIT_AGENT_I_KNOW_API_IS_SUBJECT_TO_CHANGE
#include <polkitagent/polkitagent.h>
#include <unistd.h>

static guint started, cancelled, responses;

static void fake_start(PolkitAgentSession *session) {
    g_assert_true(POLKIT_AGENT_IS_SESSION(session));
    ++started;
}

static void fake_response(PolkitAgentSession *session, const gchar *text) {
    g_assert_true(POLKIT_AGENT_IS_SESSION(session));
    g_assert_cmpstr(text, ==, "sample");
    ++responses;
}

static void fake_cancel(PolkitAgentSession *session) {
    ++cancelled;
    // Cancel emits completed synchronously on libpolkit-agent.
    g_signal_emit_by_name(session, "completed", FALSE);
}

#define polkit_agent_session_initiate fake_start
#define polkit_agent_session_response fake_response
#define polkit_agent_session_cancel fake_cancel
#include "agent.c"

typedef struct {
    int peer;
    Agent *agent;
    GCancellable *token;
    guint watch;
    guint finished, rejected;
} Fixture;

static void tick(void) {
    // Bound even a leaked or level-triggered source.
    for (int i = 0; i < 16; ++i)
        if (!g_main_context_iteration(NULL, FALSE))
            return;
    g_error("main context did not become idle");
}

static void reply(GObject *object, GAsyncResult *res, gpointer data) {
    Fixture *f = data;
    g_autoptr(GError) error = NULL;
    if (polkit_agent_listener_initiate_authentication_finish(POLKIT_AGENT_LISTENER(object), res,
                                                             &error)) {
        ++f->finished;
    } else {
        g_assert_nonnull(error);
        g_assert_cmpuint(error->domain, ==, POLKIT_ERROR);
        ++f->rejected;
    }
}

static void setup(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    int pair[2];
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair), ==, 0);
    f->peer = pair[1];
    f->agent = g_object_new(agent_get_type(), NULL);
    f->agent->fd = pair[0];
    f->agent->loop = g_main_loop_new(NULL, FALSE);
    f->token = g_cancellable_new();
    f->watch = g_unix_fd_add(pair[0], G_IO_IN | G_IO_HUP | G_IO_ERR, receive_packet, f->agent);
    started = cancelled = responses = 0;
}

static void teardown(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    g_source_remove(f->watch);
    tick();
    g_assert_null(f->agent->task);
    g_assert_null(f->agent->session);
    g_assert_null(f->agent->cookie);
    g_assert_null(f->agent->users);
    g_assert_cmpuint(f->agent->timer, ==, 0);
    g_assert_cmpuint(f->agent->cancel_watch, ==, 0);
    close(f->agent->fd);
    if (f->peer >= 0)
        close(f->peer);
    g_main_loop_unref(f->agent->loop);
    g_object_unref(f->agent);
    g_object_unref(f->token);
}

static void challenge(Fixture *f) {
    GList *identities = g_list_append(NULL, polkit_unix_user_new(0));
    identities = g_list_append(identities, polkit_unix_user_new(getuid()));
    PolkitDetails *details = polkit_details_new();
    polkit_agent_listener_initiate_authentication(POLKIT_AGENT_LISTENER(f->agent), "org.test",
                                                  "Example", "", details, "private-cookie",
                                                  identities, f->token, reply, f);
    g_object_unref(details);
    g_list_free_full(identities, g_object_unref);
    tick();
}

static void expect(Fixture *f, char kind, guint32 serial) {
    guint8 buf[MAX_PACKET];
    ssize_t n = recv(f->peer, buf, sizeof buf, MSG_DONTWAIT);
    g_assert_cmpint(n, >=, HEADER);
    g_assert_cmpint(buf[0], ==, kind);
    guint32 id;
    memcpy(&id, buf + 1, sizeof id);
    g_assert_cmpuint(GUINT32_FROM_BE(id), ==, serial);
    guint fields = 0;
    for (ssize_t pos = HEADER; pos < n; ++fields) {
        g_assert_cmpint(n - pos, >=, 2);
        guint16 len;
        memcpy(&len, buf + pos, 2);
        pos += 2;
        len = GUINT16_FROM_BE(len);
        g_assert_cmpint(n - pos, >=, len);
        g_autofree char *text = g_strndup((const char *)buf + pos, len);
        g_assert_null(strstr(text, "private-cookie"));
        if (kind == 'B' && fields == 0)
            g_assert_cmpstr(text, ==, "org.test");
        pos += len;
    }
    g_assert_cmpuint(fields, ==, kind == 'B' ? 4 : (kind == 'E' || kind == 'F') ? 0 : 1);
}

#define PACKET(f, raw)                                                                             \
    do {                                                                                           \
        g_assert_cmpint(send((f)->peer, raw, sizeof(raw) - 1, 0), ==, sizeof(raw) - 1);            \
        tick();                                                                                    \
    } while (0)

static void conversation(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    challenge(f);
    g_assert_cmpuint(f->rejected, ==, 1);
    g_assert_cmpuint(started, ==, 0);
    PACKET(f, "S\0\0\0\1\0\1"
              "1");
    g_assert_cmpuint(started, ==, 1);
    PolkitAgentSession *session = f->agent->session;
    PolkitIdentity *identity;
    g_object_get(session, "identity", &identity, NULL);
    g_assert_cmpint(polkit_unix_user_get_uid(POLKIT_UNIX_USER(identity)), ==, getuid());
    g_object_unref(identity);
    for (int echo = 0; echo <= 1; ++echo) {
        g_signal_emit_by_name(session, "request", "Prompt", echo);
        expect(f, 'P', 1);
        g_signal_emit_by_name(session, "show-info", "Waiting");
        expect(f, 'I', 1);
        PACKET(f, "R\0\0\0\1\0\6sample");
    }
    g_assert_cmpuint(responses, ==, 2);
    g_signal_emit_by_name(session, "completed", TRUE);
    tick();
    expect(f, 'E', 1);
    g_assert_cmpuint(f->finished, ==, 1);
    g_assert_cmpuint(cancelled, ==, 0);
}

static void withdraw(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    g_cancellable_cancel(f->token);
    tick();
    expect(f, 'E', 1);
    g_cancellable_reset(f->token);
    challenge(f);
    expect(f, 'B', 2);
    PACKET(f, "S\0\0\0\1\0\1"
              "0"); // late consent
    g_assert_cmpuint(started, ==, 0);
    PACKET(f, "S\0\0\0\2\0\1"
              "0");
    g_cancellable_cancel(f->token);
    tick();
    expect(f, 'E', 2);
    g_assert_cmpuint(cancelled, ==, 1);
    g_assert_cmpuint(f->rejected, ==, 2);
}

static void invalid(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    PACKET(f, "S\0\0\0\1\0\1"
              "2"); // unknown identity
    expect(f, 'E', 1);
    challenge(f);
    expect(f, 'B', 2);
    PACKET(f, "R\0\0\0\2\0\6sample"); // before consent
    expect(f, 'E', 2);
    g_assert_cmpuint(started, ==, 0);
    challenge(f);
    expect(f, 'B', 3);
    PACKET(f, "S\0\0\0\3\0\1"
              "0");
    g_signal_emit_by_name(f->agent->session, "request", "Prompt", FALSE);
    expect(f, 'P', 3);
    PACKET(f, "R\0\0\0\3\0\6a\nbbbb");
    expect(f, 'E', 3);
    g_assert_cmpuint(responses, ==, 0);
    g_assert_cmpuint(cancelled, ==, 1);
    g_assert_cmpuint(f->rejected, ==, 3);
}

static void timeout_and_cancel(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    PACKET(f, "C\0\0\0\1");
    expect(f, 'E', 1);
    challenge(f);
    expect(f, 'B', 2);
    g_source_set_ready_time(g_main_context_find_source_by_id(NULL, f->agent->timer), 0);
    tick();
    expect(f, 'E', 2);
    g_assert_cmpuint(f->rejected, ==, 2);
}

static void failure(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    PACKET(f, "S\0\0\0\1\0\1"
              "0");
    g_signal_emit_by_name(f->agent->session, "show-error", "Failed");
    expect(f, 'I', 1);
    g_signal_emit_by_name(f->agent->session, "completed", FALSE);
    expect(f, 'F', 1);
    g_source_set_ready_time(g_main_context_find_source_by_id(NULL, f->agent->timer), 0);
    tick();
    expect(f, 'E', 1);
    g_assert_cmpuint(started, ==, 1);
    g_assert_cmpuint(cancelled, ==, 0);
    g_assert_cmpuint(f->finished, ==, 1);
}

static void test_disconnect(Fixture *f, gconstpointer unused G_GNUC_UNUSED) {
    challenge(f);
    expect(f, 'B', 1);
    PACKET(f, "S\0\0\0\1\0\1"
              "0");
    close(f->peer);
    f->peer = -1;
    // One dispatch as the production loop exits on EOF.
    g_main_context_iteration(NULL, FALSE);
    g_assert_cmpuint(cancelled, ==, 1);
    g_assert_null(f->agent->task);
}

int main(int argc, char **argv) {
    g_test_init(&argc, &argv, NULL);
#define CASE(name) g_test_add("/auth/" #name, Fixture, NULL, setup, name, teardown)
    CASE(conversation);
    CASE(withdraw);
    CASE(invalid);
    CASE(timeout_and_cancel);
    CASE(failure);
    CASE(test_disconnect);
    return g_test_run();
}
