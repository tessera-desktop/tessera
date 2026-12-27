//! Wayland keyboard and pointer events, shortcuts and cursor feedback.
use super::*;

impl App {
    fn clear_pointer_focus(&mut self) {
        self.pointer_cursor.leave();
        self.pointer_on_surface = false;
        self.input.pointer_left();
        self.frames.discrete_input();
    }

    fn handle_key(&mut self, event: KeyEvent, pressed: bool, repeat: bool) {
        if pressed && self.input.ctrl() {
            match event.keysym {
                Keysym::f => {
                    self.host.focus_search();
                    self.frames.discrete_input();
                    return;
                }
                Keysym::q | Keysym::w => {
                    self.exit = true;
                    return;
                }
                _ => {}
            }
        }
        if pressed && event.keysym == Keysym::Escape && self.host.escape() {
            self.frames.discrete_input();
            return;
        }
        self.input.key(&event, pressed, repeat);
        self.frames.discrete_input();
    }
}

impl Dispatch<WlSeat, ()> for App {
    fn event(
        app: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if app.data_device.is_none()
                && let Some(mgr) = &app.data_device_manager
            {
                app.data_device = Some(mgr.get_data_device(seat, qh, ()));
            }
            if caps.contains(Capability::Keyboard) && app.keyboard.is_none() {
                app.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if caps.contains(Capability::Pointer) && app.pointer.is_none() {
                let pointer = seat.get_pointer(qh, ());
                app.cursor_device = app
                    .cursor_shapes
                    .as_ref()
                    .map(|mgr| mgr.get_pointer(&pointer, qh, ()));
                app.pointer = Some(pointer);
            } else if !caps.contains(Capability::Pointer)
                && let Some(pointer) = app.pointer.take()
            {
                app.clear_pointer_focus();
                if let Some(cursor) = app.cursor_device.take() {
                    cursor.destroy();
                }
                if pointer.version() >= 3 {
                    pointer.release();
                }
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for App {
    fn event(
        app: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                use std::os::fd::AsFd;
                app.xkb.load_keymap(fd.as_fd(), size);
            }
            wl_keyboard::Event::Enter { serial, .. } => {
                app.input_serial = serial;
                app.frames.discrete_input();
            }
            wl_keyboard::Event::Leave { .. } => {
                app.input.modifiers(Modifiers::default());
                app.frames.discrete_input();
            }
            wl_keyboard::Event::Key {
                time,
                key,
                state: WEnum::Value(state),
                ..
            } => {
                let pressed = state == KeyState::Pressed;
                let ev = app.xkb.key_event(key, time);
                app.handle_key(ev, pressed, false);
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                app.xkb
                    .update_modifiers(mods_depressed, mods_latched, mods_locked, group);
                app.input.modifiers(app.xkb.modifiers);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for App {
    fn event(
        app: &mut Self,
        pointer: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if app.pointer.as_ref() != Some(pointer) {
            return;
        }
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                if surface == app.wl_surface {
                    app.pointer_on_surface = true;
                    app.pointer_cursor.enter(serial);
                    app.pointer_pos = (surface_x, surface_y);
                    app.input.pointer_moved(app.pointer_pos);
                    app.frames.discrete_input();
                }
            }
            wl_pointer::Event::Leave { surface, .. } => {
                if surface == app.wl_surface {
                    app.clear_pointer_focus();
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if app.pointer_on_surface {
                    app.pointer_pos = (surface_x, surface_y);
                    app.input.pointer_moved(app.pointer_pos);
                    app.frames.continuous_input();
                }
            }
            wl_pointer::Event::Button {
                serial,
                button,
                state: WEnum::Value(state),
                ..
            } => {
                if app.pointer_on_surface {
                    let pressed = state == ButtonState::Pressed;
                    if pressed {
                        if button == tessera_wl_client::BTN_LEFT
                            && app.host.chrome.visible()
                            && !app.host.overlay_open
                            && let Some(seat) = &app.seat
                        {
                            if let Some(surface) = &app.surface
                                && let Some((edge, _)) = window::resize_target(
                                    &app.host,
                                    surface.logical_size(),
                                    app.pointer_pos,
                                )
                            {
                                app.xdg_toplevel.resize(seat, serial, edge);
                                return;
                            }
                            let (x, y) = (app.pointer_pos.0 as f32, app.pointer_pos.1 as f32);
                            if let Some(r) = app.host.drag_area
                                && x >= r.x
                                && y >= r.y
                                && x < r.x + r.w
                                && y < r.y + r.h
                            {
                                app.xdg_toplevel._move(seat, serial);
                                return;
                            }
                        }
                        app.input_serial = serial;
                        app.input.pointer_moved(app.pointer_pos);
                    }
                    app.input.button(button, pressed);
                    app.frames.discrete_input();
                }
            }
            event => {
                if app.pointer_on_surface
                    && let Some(delta) = app.input.scroll_frame.handle(event)
                {
                    app.input.scroll(delta);
                    app.frames.continuous_input();
                }
            }
        }
    }
}
