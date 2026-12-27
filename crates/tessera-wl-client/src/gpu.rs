//! Vulkan presentation for first-party Wayland clients (ADR-0358).
use std::rc::Rc;

use ash::vk::{self, Handle};
use optics_gfx::{Canvas, Device, DeviceFeatures, DeviceOptions, Surface};
use wayland_client::{Connection, Proxy, protocol::wl_surface::WlSurface};

#[derive(Debug)]
pub enum Error {
    Loader(ash::LoadingError),
    InvalidSurface,
    Vulkan(vk::Result),
    Graphics(optics_gfx::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Loader(err) => write!(f, "Vulkan loader: {err}"),
            Self::InvalidSurface => f.write_str("invalid Wayland display or surface"),
            Self::Vulkan(err) => write!(f, "vkCreateWaylandSurfaceKHR: {err}"),
            Self::Graphics(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Loader(err) => Some(err),
            Self::Graphics(err) => Some(err),
            _ => None,
        }
    }
}

impl From<optics_gfx::Error> for Error {
    fn from(err: optics_gfx::Error) -> Self {
        Self::Graphics(err)
    }
}

/// The Optics device owns the instance. Keep the Vulkan loader alive until
/// all native surfaces and the device itself have been released.
pub struct Gpu {
    device: Device,
    wayland: ash::khr::wayland_surface::Instance,
    surface: ash::khr::surface::Instance,
    _entry: ash::Entry,
}

impl Gpu {
    pub fn new(optional_features: DeviceFeatures) -> Result<Rc<Self>, Error> {
        let device = Device::new_with_options(DeviceOptions {
            headless: true,
            instance_extensions: &[c"VK_KHR_surface", c"VK_KHR_wayland_surface"],
            device_extensions: &[c"VK_KHR_swapchain"],
            frames_in_flight: 2,
            optional_features,
            ..Default::default()
        })?;
        // SAFETY: load the system Vulkan loader and resolve instance functions
        // for the live instance owned by device. Ash never destroys the instance.
        let entry = unsafe { ash::Entry::load() }.map_err(Error::Loader)?;
        let instance = unsafe {
            ash::Instance::load(
                entry.static_fn(),
                vk::Instance::from_raw(device.vk_instance() as usize as u64),
            )
        };
        Ok(Rc::new(Self {
            device,
            wayland: ash::khr::wayland_surface::Instance::new(&entry, &instance),
            surface: ash::khr::surface::Instance::new(&entry, &instance),
            _entry: entry,
        }))
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    /// The caller owns the Wayland role and must unmap before destroying wl_surface.
    pub fn swapchain(
        self: &Rc<Self>,
        wl: &WlSurface,
        (width, height): (u32, u32),
    ) -> Result<Swapchain, Error> {
        let backend = wl.backend().upgrade().ok_or(Error::InvalidSurface)?;
        let display = backend.display_ptr();
        let proxy = wl.id().as_ptr();
        if display.is_null() || proxy.is_null() || !wl.is_alive() {
            return Err(Error::InvalidSurface);
        }
        let info = vk::WaylandSurfaceCreateInfoKHR::default()
            .display(display.cast())
            .surface(proxy.cast());
        // SAFETY: both proxies belong to the same live connection.
        let handle =
            unsafe { self.wayland.create_wayland_surface(&info, None) }.map_err(Error::Vulkan)?;
        let native = NativeSurface {
            gpu: Rc::clone(self),
            handle,
            _connection: Connection::from_backend(backend),
        };
        // SAFETY: native owns the VkSurfaceKHR and drops after the Optics
        // swapchain, including when canvas creation fails.
        let surface = unsafe {
            Surface::from_vk(
                &self.device,
                handle.as_raw() as usize as *mut _,
                width,
                height,
                true,
            )
        }?;
        let canvas = Canvas::new(&surface)?;
        Ok(Swapchain {
            canvas,
            surface,
            native,
        })
    }
}

struct NativeSurface {
    gpu: Rc<Gpu>,
    handle: vk::SurfaceKHR,
    _connection: Connection,
}

impl Drop for NativeSurface {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner and the swapchain is gone.
        unsafe { self.gpu.surface.destroy_surface(self.handle, None) };
    }
}

/// Fields drop in declaration order. Keep the canvas and surface together
/// so neither can escape the native surface's lifetime.
pub struct Swapchain {
    canvas: Canvas,
    surface: Surface,
    native: NativeSurface,
}

impl Swapchain {
    pub fn parts(&mut self) -> (&Surface, &mut Canvas) {
        (&self.surface, &mut self.canvas)
    }
    pub fn size(&self) -> (u32, u32) {
        self.surface.size()
    }
    pub fn resize(&mut self, size: (u32, u32)) -> Result<bool, optics_gfx::Error> {
        if self.size() == size {
            return Ok(false);
        }
        self.surface.resize(size.0, size.1)?;
        Ok(true)
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        if let Err(error) = self.native.gpu.device.wait_idle() {
            log::error!("GPU wait failed during surface teardown: {error}");
        }
    }
}

/// Round the viewport to whole device pixels, keeping both dimensions nonzero.
pub fn physical_size(logical: (u32, u32), scale: f32) -> (u32, u32) {
    let pixels = |n: u32| (n.max(1) as f32 * scale.max(0.01)).round().max(1.0) as u32;
    (pixels(logical.0), pixels(logical.1))
}

#[test]
fn fractional_scales_round_to_whole_device_pixels() {
    assert_eq!(physical_size((960, 640), 1.25), (1200, 800));
    assert_eq!(physical_size((101, 33), 1.5), (152, 50));
    assert_eq!(physical_size((0, 0), 2.0), (2, 2));
}
