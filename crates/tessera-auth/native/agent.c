// GLib's default context owns all listener, helper and compositor callbacks.
// Only polkit's own helper reports successful authentication to polkitd.
// The local socket carries neither a cookie nor an authority decision.
#define POLKIT_AGENT_I_KNOW_API_IS_SUBJECT_TO_CHANGE
#include <polkitagent/polkitagent.h>

#include <errno.h>
#include <glib-unix.h>
#include <string.h>
#include <sys/socket.h>

enum {
    MAX_PACKET = 16384,
    HEADER = 5,
    MAX_USERS = 32,
    MAX_REPLY = 1024,
    TIMEOUT_MS = 120000,
    FAILURE_NOTICE_MS = 1800,
};

typedef struct {
    PolkitAgentListener parent;
    GMainLoop *loop;
    int fd;
    guint32 serial;

    // One authority request at a time. Never queue an out-of-context prompt.
    GTask *task;
    GPtrArray *users;
    gchar *cookie;
    guint cancel_watch;
    guint timer;
    PolkitAgentSession *session;
    gboolean expecting_response;
} Agent;

typedef PolkitAgentListenerClass AgentClass;
G_DEFINE_TYPE(Agent, agent, POLKIT_AGENT_TYPE_LISTENER)

static void agent_init(Agent *agent) {
    agent->fd = -1;
}

static gboolean send_event(Agent *agent, char kind, const gchar **fields, guint n) {
    guint8 packet[MAX_PACKET];
    packet[0] = kind;
    guint32 id = GUINT32_TO_BE(agent->serial);
    memcpy(packet + 1, &id, sizeof id);
    gsize len = HEADER;
    for (guint i = 0; i < n; ++i) {
        gsize bytes = strnlen(fields[i], MAX_PACKET);
        if (len + 2 + bytes > MAX_PACKET || !g_utf8_validate(fields[i], bytes, NULL))
            return FALSE;
        guint16 prefix = GUINT16_TO_BE(bytes);
        memcpy(packet + len, &prefix, sizeof prefix);
        memcpy(packet + len + 2, fields[i], bytes);
        len += 2 + bytes;
    }
    ssize_t sent;
    do {
        sent = send(agent->fd, packet, len, MSG_DONTWAIT | MSG_NOSIGNAL);
    } while (sent < 0 && errno == EINTR);
    if (sent != (ssize_t)len) {
        // On transport loss even an End might be lost. EOF dismisses the modal.
        g_main_loop_quit(agent->loop);
        return FALSE;
    }
    return TRUE;
}

static void finish(Agent *agent, gboolean cancelled) {
    GTask *task = g_steal_pointer(&agent->task);
    if (!task)
        return;
    g_clear_handle_id(&agent->timer, g_source_remove);
    g_clear_handle_id(&agent->cancel_watch, g_source_remove);

    if (agent->session) {
        // cancel() can emit completed synchronously. Disconnect first.
        g_signal_handlers_disconnect_by_data(agent->session, agent);
        polkit_agent_session_cancel(agent->session);
        g_clear_object(&agent->session);
    }
    agent->expecting_response = FALSE;
    g_clear_pointer(&agent->users, g_ptr_array_unref);
    if (agent->cookie) {
        explicit_bzero(agent->cookie, strlen(agent->cookie));
        g_clear_pointer(&agent->cookie, g_free);
    }
    send_event(agent, 'E', NULL, 0);
    if (cancelled)
        g_task_return_new_error(task, POLKIT_ERROR, POLKIT_ERROR_CANCELLED, "Challenge cancelled");
    else
        // TRUE denotes completion of the interaction, including a failed PAM
        // attempt. The helper supplies the separate authorization result.
        g_task_return_boolean(task, TRUE);
    g_object_unref(task);
}

static gboolean cancel(gpointer data) {
    finish(data, TRUE);
    return G_SOURCE_REMOVE;
}

static gboolean on_cancel(GCancellable *cancellable G_GNUC_UNUSED, gpointer data) {
    return cancel(data);
}

static gboolean finish_notice(gpointer data) {
    finish(data, FALSE);
    return G_SOURCE_REMOVE;
}

static void completed(PolkitAgentSession *session, gboolean success, Agent *agent) {
    g_signal_handlers_disconnect_by_data(session, agent);
    g_clear_object(&agent->session);
    agent->expecting_response = FALSE;
    if (success) {
        finish(agent, FALSE);
        return;
    }
    // Do not re-initiate PAM. A further attempt requires a fresh challenge.
    if (!send_event(agent, 'F', NULL, 0)) {
        cancel(agent);
        return;
    }
    g_clear_handle_id(&agent->timer, g_source_remove);
    agent->timer = g_timeout_add(FAILURE_NOTICE_MS, finish_notice, agent);
}

static void notice(PolkitAgentSession *session G_GNUC_UNUSED, const gchar *text, Agent *agent) {
    if (!send_event(agent, 'I', &text, 1))
        cancel(agent);
}

static void prompt(PolkitAgentSession *session G_GNUC_UNUSED, const gchar *text,
                   gboolean echo_on G_GNUC_UNUSED, Agent *agent) {
    // Mask both kinds of PAM input and never permit speculative replies.
    if (agent->expecting_response || !send_event(agent, 'P', &text, 1)) {
        cancel(agent);
        return;
    }
    agent->expecting_response = TRUE;
}

static void select_user(Agent *agent, const gchar *index) {
    guint64 selected;
    if (!agent->users ||
        !g_ascii_string_to_unsigned(index, 10, 0, agent->users->len - 1, &selected, NULL)) {
        cancel(agent);
        return;
    }
    PolkitIdentity *identity = g_ptr_array_index(agent->users, selected);
    agent->session = polkit_agent_session_new(identity, agent->cookie);
    g_clear_pointer(&agent->users, g_ptr_array_unref);
    if (!agent->session) {
        cancel(agent);
        return;
    }
    g_signal_connect(agent->session, "completed", G_CALLBACK(completed), agent);
    g_signal_connect(agent->session, "request", G_CALLBACK(prompt), agent);
    g_signal_connect(agent->session, "show-info", G_CALLBACK(notice), agent);
    g_signal_connect(agent->session, "show-error", G_CALLBACK(notice), agent);
    // Explicit physical confirmation precedes even passwordless helper use.
    polkit_agent_session_initiate(agent->session);
}

static void handle_reply(Agent *agent, const guint8 *packet, gsize len) {
    if (!agent->task)
        return;
    if (len < HEADER || len > HEADER + 2 + MAX_REPLY) {
        cancel(agent);
        return;
    }
    guint32 id;
    memcpy(&id, packet + 1, sizeof id);
    if (GUINT32_FROM_BE(id) != agent->serial)
        return; // Late response to a challenge closed by polkitd.
    GCancellable *token = g_task_get_cancellable(agent->task);
    if (g_cancellable_is_cancelled(token) || len < HEADER + 2) {
        cancel(agent); // Includes the header-only Cancel packet.
        return;
    }
    guint16 prefix;
    memcpy(&prefix, packet + HEADER, sizeof prefix);
    const gchar *text = (const gchar *)packet + HEADER + 2;
    gsize bytes = len - HEADER - 2;
    // recv buffer is terminated. The helper consumes one line per question.
    if (GUINT16_FROM_BE(prefix) != bytes || !g_utf8_validate(text, bytes, NULL) ||
        strpbrk(text, "\r\n")) {
        cancel(agent);
        return;
    }
    if (packet[0] == 'S') {
        select_user(agent, text);
    } else if (packet[0] == 'R' && agent->expecting_response) {
        agent->expecting_response = FALSE;
        polkit_agent_session_response(agent->session, text);
    } else {
        cancel(agent);
    }
}

static gboolean receive_packet(int fd, GIOCondition condition, gpointer data) {
    Agent *agent = data;
    guint8 packet[HEADER + 2 + MAX_REPLY + 1];
    if (!(condition & (G_IO_HUP | G_IO_ERR | G_IO_NVAL))) {
        ssize_t n = recv(fd, packet, sizeof packet - 1, MSG_DONTWAIT | MSG_TRUNC);
        if (n < 0 && (errno == EAGAIN || errno == EINTR))
            return G_SOURCE_CONTINUE;
        if (n > 0) {
            packet[MIN((gsize)n, sizeof packet - 1)] = 0;
            handle_reply(agent, packet, n);
            explicit_bzero(packet, sizeof packet);
            return G_SOURCE_CONTINUE;
        }
    }

    cancel(agent);
    g_main_loop_quit(agent->loop);
    return G_SOURCE_CONTINUE; // Owner removes this source after the loop exits.
}

static void begin(PolkitAgentListener *listener, const gchar *action, const gchar *message,
                  const gchar *icon G_GNUC_UNUSED, PolkitDetails *details G_GNUC_UNUSED,
                  const gchar *cookie, GList *identities, GCancellable *token,
                  GAsyncReadyCallback callback, gpointer data) {
    Agent *agent = (Agent *)listener;
    g_autoptr(GTask) task = g_task_new(listener, token, callback, data);
    g_task_set_check_cancellable(task, FALSE); // Map to POLKIT_ERROR_CANCELLED.
    if (agent->task || g_cancellable_is_cancelled(token)) {
        g_task_return_new_error(task, POLKIT_ERROR, POLKIT_ERROR_CANCELLED, "Unavailable");
        return;
    }

    g_autoptr(GPtrArray) users = g_ptr_array_new_with_free_func(g_object_unref);
    const gchar *fields[MAX_USERS + 2] = {action, message};
    g_autoptr(GPtrArray) labels = g_ptr_array_new_with_free_func(g_free);
    for (GList *item = identities; item; item = item->next) {
        if (!POLKIT_IS_UNIX_USER(item->data))
            continue;
        PolkitUnixUser *user = POLKIT_UNIX_USER(item->data);
        gint uid = polkit_unix_user_get_uid(user);
        if (uid < 0)
            continue;
        if (users->len == MAX_USERS) {
            g_task_return_new_error(task, POLKIT_ERROR, POLKIT_ERROR_FAILED, "Too many identities");
            return;
        }
        const gchar *name = polkit_unix_user_get_name(user);
        gchar *label = name && *name && g_utf8_validate(name, -1, NULL)
                           ? g_strdup_printf("%s (UID %d)", name, uid)
                           : g_strdup_printf("UID %d", uid);
        fields[2 + users->len] = label;
        g_ptr_array_add(labels, label);
        g_ptr_array_add(users, g_object_ref(item->data));
    }

    if (++agent->serial == 0)
        ++agent->serial;
    if (!users->len || !action || !*action || !message || !cookie || !*cookie ||
        !send_event(agent, 'B', fields, users->len + 2)) {
        g_task_return_new_error(task, POLKIT_ERROR, POLKIT_ERROR_FAILED, "Invalid challenge");
        return;
    }

    agent->task = g_steal_pointer(&task);
    agent->users = g_steal_pointer(&users);
    agent->cookie = g_strdup(cookie);
    agent->timer = g_timeout_add(TIMEOUT_MS, cancel, agent);
    if (token) {
        // Cancellation can come from another thread. Marshal it onto this
        // context, allowing a synchronous helper signal to finish first.
        g_autoptr(GSource) source = g_cancellable_source_new(token);
        g_source_set_callback(source, G_SOURCE_FUNC(on_cancel), agent, NULL);
        agent->cancel_watch = g_source_attach(source, NULL);
    }
}

static gboolean result(PolkitAgentListener *listener, GAsyncResult *res, GError **error) {
    g_return_val_if_fail(g_task_is_valid(res, listener), FALSE);
    return g_task_propagate_boolean(G_TASK(res), error);
}

static void agent_class_init(AgentClass *klass) {
    klass->initiate_authentication = begin;
    klass->initiate_authentication_finish = result;
}

static void authority_lost(GDBusConnection *bus G_GNUC_UNUSED, const gchar *name G_GNUC_UNUSED,
                           gpointer data) {
    // The library re-registers the listener on daemon restart. An in-flight
    // cookie belongs to the previous authority and must never be resumed.
    cancel(data);
}

// The Rust owner lends the socket for the duration of this call only.
int tessera_auth_run(int fd, const char *session_id) {
    if (!session_id || !*session_id)
        return 1;
    Agent *agent = g_object_new(agent_get_type(), NULL);
    agent->fd = fd;
    agent->loop = g_main_loop_new(NULL, FALSE);
    PolkitSubject *subject = polkit_unix_session_new(session_id);
    g_autoptr(GError) error = NULL;
    gpointer registration = polkit_agent_listener_register(POLKIT_AGENT_LISTENER(agent),
                                                           POLKIT_AGENT_REGISTER_FLAGS_NONE,
                                                           subject, NULL, NULL, &error);
    g_object_unref(subject);
    int status = 0;
    if (!registration) {
        // polkitd uses the generic FAILED code even for a duplicate. This
        // diagnostic only controls restart backoff. Never replace the owner.
        status = error && strstr(error->message, "authentication agent already exists") ? 2 : 1;
        g_printerr(status == 2 ? "tessera-auth: session already has an authentication agent\n"
                               : "tessera-auth: could not register with system polkit\n");
    } else {
        g_printerr("tessera-auth: registered with system polkit for this session\n");
        guint owner_watch =
            g_bus_watch_name(G_BUS_TYPE_SYSTEM, "org.freedesktop.PolicyKit1",
                             G_BUS_NAME_WATCHER_FLAGS_NONE, NULL, authority_lost, agent, NULL);
        guint watch =
            g_unix_fd_add(fd, G_IO_IN | G_IO_ERR | G_IO_HUP | G_IO_NVAL, receive_packet, agent);
        g_main_loop_run(agent->loop);
        g_source_remove(watch);
        g_bus_unwatch_name(owner_watch);
        cancel(agent);
        polkit_agent_listener_unregister(registration);
    }
    g_main_loop_unref(agent->loop);
    g_object_unref(agent);
    return status;
}
