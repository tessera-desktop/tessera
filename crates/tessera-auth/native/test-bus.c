// Exercise the native registration, cancellation and unregister contract
// on an isolated GTestDBus. Only the agent uses the default GLib context.
#define POLKIT_AGENT_I_KNOW_API_IS_SUBJECT_TO_CHANGE
#include <polkitagent/polkitagent.h>
#include <poll.h>
#include <unistd.h>
#define polkit_agent_session_initiate(session) g_error("unexpected PAM attempt")
#include "agent.c"

#define AUTHORITY "org.freedesktop.PolicyKit1"
#define AGENT_IFACE AUTHORITY ".AuthenticationAgent"

static const gchar xml[] = "<node><interface name='" AUTHORITY ".Authority'>"
                           "<method name='RegisterAuthenticationAgent'>"
                           "<arg type='(sa{sv})'/><arg type='s'/><arg type='s'/></method>"
                           "<method name='UnregisterAuthenticationAgent'>"
                           "<arg type='(sa{sv})'/><arg type='s'/></method>"
                           "</interface></node>";

typedef struct {
    int fd;
    gboolean registered, cancelled, unregistered, lose_name;
} Mock;

static void expect(Mock *mock, char kind) {
    struct pollfd pfd = {.fd = mock->fd, .events = POLLIN};
    g_assert_cmpint(poll(&pfd, 1, 3000), ==, 1);
    guint8 packet[MAX_PACKET];
    ssize_t n = recv(mock->fd, packet, sizeof packet, MSG_DONTWAIT);
    g_assert_cmpint(n, >=, HEADER);
    g_assert_cmpint(packet[0], ==, kind);
    g_assert_cmpmem(packet + 1, 4, "\0\0\0\1", 4);
}

static void cancelled(GObject *object, GAsyncResult *res, gpointer data) {
    Mock *mock = data;
    g_autoptr(GError) error = NULL;
    g_autoptr(GVariant) reply =
        g_dbus_connection_call_finish(G_DBUS_CONNECTION(object), res, &error);
    g_assert_null(reply);
    g_assert_error(error, POLKIT_ERROR, POLKIT_ERROR_CANCELLED);
    mock->cancelled = TRUE;
    close(mock->fd);
}

static void method(GDBusConnection *conn, const gchar *sender, const gchar *path G_GNUC_UNUSED,
                   const gchar *iface G_GNUC_UNUSED, const gchar *name, GVariant *args,
                   GDBusMethodInvocation *call, gpointer data) {
    Mock *mock = data;
    const gchar *scope, *session;
    g_autoptr(GVariant) attrs = NULL;
    g_variant_get_child(args, 0, "(&s@a{sv})", &scope, &attrs);
    g_assert_cmpstr(scope, ==, "unix-session");
    g_assert_true(g_variant_lookup(attrs, "session-id", "&s", &session));
    g_assert_cmpstr(session, ==, "test-session");
    if (g_str_equal(name, "UnregisterAuthenticationAgent")) {
        g_assert_true(mock->cancelled);
        mock->unregistered = TRUE;
        g_dbus_method_invocation_return_value(call, NULL);
        return;
    }
    if (mock->unregistered) {
        // Simulate a different provider winning the race on a fresh launch.
        g_dbus_method_invocation_return_dbus_error(
            call, AUTHORITY ".Error.Failed",
            "An authentication agent already exists for the given subject");
        return;
    }
    g_assert_false(mock->registered);
    mock->registered = TRUE;
    const gchar *destination;
    g_variant_get_child(args, 2, "&s", &destination);
    g_autofree gchar *object_path = g_strdup(destination);
    g_autofree gchar *target = g_strdup(sender);
    g_dbus_method_invocation_return_value(call, NULL);

    GVariant *challenge = g_variant_new_parsed(
        "('org.test', 'Example', '', @a{ss} {}, 'cookie', [('unix-user', {'uid': <uint32 0>})])");
    g_dbus_connection_call(conn, target, object_path, AGENT_IFACE, "BeginAuthentication", challenge,
                           NULL, G_DBUS_CALL_FLAGS_NONE, 4000, NULL, cancelled, mock);
    expect(mock, 'B');
    g_autoptr(GError) error = NULL;
    if (mock->lose_name) {
        g_autoptr(GVariant) release = g_dbus_connection_call_sync(
            conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
            "ReleaseName", g_variant_new("(s)", AUTHORITY), G_VARIANT_TYPE("(u)"),
            G_DBUS_CALL_FLAGS_NONE, 3000, NULL, &error);
        g_assert_no_error(error);
        g_assert_nonnull(release);
        expect(mock, 'E');
        return;
    }

    g_autoptr(GVariant) result = g_dbus_connection_call_sync(
        conn, target, object_path, AGENT_IFACE, "CancelAuthentication",
        g_variant_new("(s)", "cookie"), NULL, G_DBUS_CALL_FLAGS_NONE, 3000, NULL, &error);
    g_assert_no_error(error);
    g_assert_nonnull(result);
    expect(mock, 'E');
}

static gpointer run_service(gpointer data) {
    GMainLoop *loop = data;
    GMainContext *context = g_main_loop_get_context(loop);
    g_main_context_push_thread_default(context);
    g_main_loop_run(loop);
    g_main_context_pop_thread_default(context);
    return NULL;
}

int main(void) {
    alarm(12);
    // Set the address before any GIO bus lookup or thread creation. No
    // fallback to the host system bus, even if starting the fixture fails.
    g_assert_true(g_setenv("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent", TRUE));
    g_autoptr(GTestDBus) bus = g_test_dbus_new(G_TEST_DBUS_NONE);
    g_test_dbus_up(bus);
    const gchar *address = g_test_dbus_get_bus_address(bus);
    g_assert_nonnull(address);
    g_assert_true(g_setenv("DBUS_SYSTEM_BUS_ADDRESS", address, TRUE));

    int pair[2];
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair), ==, 0);
    Mock mock = {.fd = pair[1]};
    g_autoptr(GMainContext) context = g_main_context_new();
    g_autoptr(GMainLoop) loop = g_main_loop_new(context, FALSE);
    g_main_context_push_thread_default(context);
    g_autoptr(GError) error = NULL;
    g_autoptr(GDBusConnection) conn =
        g_dbus_connection_new_for_address_sync(address,
                                               G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
                                                   G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
                                               NULL, NULL, &error);
    g_assert_no_error(error);
    g_autoptr(GDBusNodeInfo) info = g_dbus_node_info_new_for_xml(xml, &error);
    g_assert_no_error(error);
    const GDBusInterfaceVTable vtable = {.method_call = method};
    guint id = g_dbus_connection_register_object(conn, "/org/freedesktop/PolicyKit1/Authority",
                                                 info->interfaces[0], &vtable, &mock, NULL, &error);
    g_assert_no_error(error);
    g_autoptr(GVariant) reply = g_dbus_connection_call_sync(
        conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
        "RequestName", g_variant_new("(su)", AUTHORITY, 0u), G_VARIANT_TYPE("(u)"),
        G_DBUS_CALL_FLAGS_NONE, 3000, NULL, &error);
    g_assert_no_error(error);
    guint32 owned;
    g_variant_get(reply, "(u)", &owned);
    g_assert_cmpuint(owned, ==, 1);
    g_main_context_pop_thread_default(context);

    GThread *service = g_thread_new("test-authority", run_service, loop);
    g_assert_cmpint(tessera_auth_run(pair[0], "test-session"), ==, 0);
    close(pair[0]);
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair), ==, 0);
    g_assert_cmpint(tessera_auth_run(pair[0], "test-session"), ==, 2);
    close(pair[0]);
    close(pair[1]);
    g_main_loop_quit(loop);
    g_thread_join(service);
    g_assert_true(mock.registered && mock.cancelled && mock.unregistered);
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair), ==, 0);
    mock = (Mock){.fd = pair[1], .lose_name = TRUE};
    service = g_thread_new("test-lost-authority", run_service, loop);
    g_assert_cmpint(tessera_auth_run(pair[0], "test-session"), ==, 0);
    close(pair[0]);
    g_main_loop_quit(loop);
    g_thread_join(service);
    g_assert_true(mock.registered && mock.cancelled);
    g_dbus_connection_unregister_object(conn, id);
    g_dbus_connection_close_sync(conn, NULL, NULL);
    g_test_dbus_down(bus);
    return 0;
}
