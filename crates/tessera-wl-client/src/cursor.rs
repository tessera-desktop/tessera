//! Cursor requests use the latest wl_pointer.enter serial, even during a drag.
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Show(Shape),
    Hide,
}

/// The cursor is valid only during one pointer focus. Reapply it on entry,
/// even if the previous surface requested the same shape.
#[derive(Default)]
pub struct PointerCursor {
    enter_serial: Option<u32>,
    applied: Option<Request>,
}

impl PointerCursor {
    pub fn enter(&mut self, serial: u32) {
        self.enter_serial = Some(serial);
        self.applied = None;
    }

    pub fn leave(&mut self) {
        *self = Self::default();
    }

    fn change(&mut self, shape: Option<u32>) -> Option<(u32, Request)> {
        let serial = self.enter_serial?;
        let request = match shape {
            Some(value) => Request::Show(Shape::try_from(value).ok()?),
            None => Request::Hide,
        };
        if self.applied == Some(request) {
            return None;
        }
        self.applied = Some(request);
        Some((serial, request))
    }

    /// Use a wp_cursor_shape_device_v1 shape, or hide with a null cursor
    /// surface. Only hide if we can restore a visible shape afterwards.
    pub fn apply(
        &mut self,
        pointer: Option<&WlPointer>,
        device: Option<&WpCursorShapeDeviceV1>,
        shape: Option<u32>,
    ) {
        let (Some(pointer), Some(device)) = (pointer, device) else {
            return;
        };
        if let Some((serial, request)) = self.change(shape) {
            match request {
                Request::Show(shape) => device.set_shape(serial, shape),
                Request::Hide => pointer.set_cursor(serial, None, 0, 0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_cursor_restores_on_the_same_enter_and_refreshes_on_reentry() {
        let mut cursor = PointerCursor::default();
        let text = Some(Shape::Text as u32);
        assert_eq!(cursor.change(text), None);
        cursor.enter(42);
        assert_eq!(cursor.change(text), Some((42, Request::Show(Shape::Text))));
        assert_eq!(cursor.change(None), Some((42, Request::Hide)));
        assert_eq!(cursor.change(None), None);
        assert_eq!(cursor.change(text), Some((42, Request::Show(Shape::Text))));
        assert_eq!(cursor.change(text), None);
        cursor.leave();
        assert_eq!(cursor.change(None), None);
        cursor.enter(77);
        assert_eq!(cursor.change(text), Some((77, Request::Show(Shape::Text))));
    }
}
