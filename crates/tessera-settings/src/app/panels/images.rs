//! Decode wallpapers off the UI thread and upload the latest result once.
use super::*;
use crate::kit::PortraitChange;
use optics_gfx::Device;
use std::io::Read;
use std::path::Path;
use tessera_avatar::persona::PortraitConfig;
use tessera_i18n::Message;
use tessera_image::RgbaImage;
use tessera_wl_client::{WakeReceiver, WakeSender, WakeSignal, wake_channel};

struct Thumbnail {
    image: Option<RgbaImage>,
    status: Option<Message>,
    custom: bool,
    editing: bool,
}

type PhotoResult = Result<Thumbnail, Message>;
type ResultImage = (Option<String>, Option<RgbaImage>);
pub(in crate::app) struct Loader {
    pub(in crate::app) wake: WakeSignal,
    requested: Option<Option<String>>,
    tx: WakeSender<ResultImage>,
    rx: WakeReceiver<ResultImage>,
    photos: WakeSender<PhotoResult>,
    selected: WakeReceiver<PhotoResult>,
}

fn read_image(path: &str) -> Option<RgbaImage> {
    let p = Path::new(path);
    if !p.is_absolute() || !p.is_file() {
        return None;
    }
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut data = Vec::new();
    std::fs::File::open(p)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    tessera_image::decode_memory_bounded(&data, 8192, 128 * 1024 * 1024).ok()
}

impl Loader {
    pub(in crate::app) fn new(wake: WakeSignal) -> Self {
        let (tx, rx) = wake_channel(wake.clone());
        let (photos, selected) = wake_channel(wake.clone());
        Self {
            requested: None,
            wake,
            tx,
            rx,
            photos,
            selected,
        }
    }
    pub(in crate::app) fn request(&mut self, host: &SettingsHost) {
        if !matches!(
            host.panel,
            Some((_, Panel::Zones { .. } | Panel::Dock { .. }))
        ) {
            return;
        }
        let source = host.snapshot().and_then(|s| {
            use tessera_desktop::settings::WallpaperMode;
            let raw = match s.wallpaper.mode {
                WallpaperMode::Image => s.wallpaper.source.as_deref(),
                WallpaperMode::Video => None,
            }?;
            let resolved = super::wallpaper::resolve_path(raw);
            resolved
                .is_absolute()
                .then(|| resolved.to_string_lossy().into_owned())
        });
        if self.requested.as_ref() == Some(&source) {
            return;
        }
        self.requested = Some(source.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let image = source
                .as_deref()
                .and_then(read_image)
                .or_else(|| {
                    tessera_image::decode_memory(tessera_wallpaper::DEFAULT_WALLPAPER_BYTES).ok()
                })
                .map(|img| {
                    let factor = (960. / img.width().max(img.height()) as f32).min(1.);
                    tessera_image::resize(
                        &img,
                        (img.width() as f32 * factor).max(1.) as u32,
                        (img.height() as f32 * factor).max(1.) as u32,
                        tessera_image::Filter::Triangle,
                    )
                });
            let _ = tx.send((source, image));
        });
    }
    pub(in crate::app) fn receive(
        &self,
        device: &Device,
        panels: &mut Panels,
        host: &mut SettingsHost,
    ) -> bool {
        let mut updated = false;
        if let Ok(result) = self.selected.try_recv() {
            host.portrait_status = match result {
                Err(Message::Cancel) => None,
                Err(error) => Some(error),
                Ok(result) => {
                    let new_image = result
                        .image
                        .as_ref()
                        .map(|image| {
                            Image::from_bytes(
                                device,
                                image.width(),
                                image.height(),
                                optics_gfx::Format::Rgba8Unorm,
                                image.as_raw(),
                            )
                        })
                        .transpose();
                    match (new_image, result.image) {
                        (Ok(Some(texture)), Some(raw)) if result.editing => {
                            host.portrait_editing = Some(texture.size());
                            panels.draft = Some((std::sync::Arc::new(raw), texture));
                            None
                        }
                        (Ok(texture), _) => {
                            panels.draft = None;
                            host.portrait_editing = None;
                            host.portrait_custom = result.custom;
                            host.has_portrait_photo = texture.is_some();
                            panels.portrait = texture;
                            result.status
                        }
                        (Err(_), _) => Some(Message::AccountFailed),
                    }
                }
            };
            updated = true;
        }
        while let Ok((source, Some(image))) = self.rx.try_recv() {
            if self.requested.as_ref() != Some(&source) {
                continue;
            }
            if let Ok(texture) = Image::from_bytes(
                device,
                image.width(),
                image.height(),
                optics_gfx::Format::Rgba8Unorm,
                image.as_raw(),
            ) {
                panels.wallpaper = Some(texture);
                return true;
            }
        }
        updated
    }
}

fn cropped(source: &RgbaImage, crop: crate::kit::Crop) -> RgbaImage {
    let (x, y, side) = crop.square(source.width(), source.height());
    let mut image = RgbaImage::new(side, side);
    for (row, bytes) in image
        .as_mut_raw()
        .chunks_exact_mut(side as usize * 4)
        .enumerate()
    {
        let start = ((row + y as usize) * source.width() as usize + x as usize) * 4;
        bytes.copy_from_slice(&source.as_raw()[start..start + bytes.len()]);
    }
    tessera_image::resize(&image, 512, 512, tessera_image::Filter::Triangle)
}

fn thumbnail(
    action: Option<PortraitChange>,
    preview: bool,
    title: &str,
    config: &PortraitConfig,
    draft: Option<&RgbaImage>,
    crop: crate::kit::Crop,
) -> PhotoResult {
    use Message::AccountFailed;
    let status = action.as_ref().map(|_| {
        if preview {
            Message::AccountPreview
        } else {
            Message::AccountSaved
        }
    });
    let (image, custom) = match action {
        Some(PortraitChange::Choose) => {
            let path = super::chooser::choose_filtered(title, super::chooser::FileFilter::Image)
                .map_err(|_| AccountFailed)?
                .ok_or(Message::Cancel)?;
            let raw = read_image(&path).ok_or(AccountFailed)?;
            let ratio = 2048. / raw.width().max(raw.height()) as f32;
            let image = if ratio < 1. {
                tessera_image::resize(
                    &raw,
                    (raw.width() as f32 * ratio).round().max(1.) as u32,
                    (raw.height() as f32 * ratio).round().max(1.) as u32,
                    tessera_image::Filter::Triangle,
                )
            } else {
                raw
            };
            return Ok(Thumbnail {
                image: Some(image),
                custom: false,
                editing: true,
                status: None,
            });
        }
        Some(PortraitChange::Save) => {
            let photo = cropped(draft.ok_or(AccountFailed)?, crop);
            if !preview {
                config.save_photo(&photo).map_err(|_| AccountFailed)?;
            }
            (Some(PortraitConfig::photo_pixels(&photo)), true)
        }
        Some(PortraitChange::Automatic) => {
            if !preview {
                config.reset_selection().map_err(|_| AccountFailed)?;
            }
            (
                PortraitConfig::new(config.candidates().to_vec())
                    .try_user_pixels()
                    .ok()
                    .flatten(),
                false,
            )
        }
        None => (
            config.try_user_pixels().ok().flatten(),
            config.has_selection(),
        ),
        Some(PortraitChange::Cancel) => unreachable!("handled before spawning"),
    };
    Ok(Thumbnail {
        image,
        status,
        custom,
        editing: false,
    })
}

impl Panels {
    pub(in crate::app) fn portrait(
        &mut self,
        host: &mut SettingsHost,
        loader: &Loader,
        i18n: &tessera_i18n::Localizer,
    ) -> bool {
        let Some((_, Panel::Portrait(request, crop))) = &mut host.panel else {
            return false;
        };
        let busy = matches!(
            host.portrait_status,
            Some(Message::AccountChoosing | Message::AccountLoading)
        );
        if busy || (self.loaded && request.is_none()) {
            return false;
        }
        self.loaded = true;
        let action = request.take();
        if matches!(action, Some(PortraitChange::Cancel)) {
            self.draft = None;
            host.portrait_editing = None;
            host.portrait_status = None;
            return true;
        }
        let crop = *crop;
        let draft = self.draft.as_ref().map(|(pixels, _)| pixels.clone());
        let preview = host.preview_only;
        let tx = loader.photos.clone();
        let title = i18n.text(Message::AccountChoose);
        host.portrait_status = Some(if matches!(action, Some(PortraitChange::Choose)) {
            Message::AccountChoosing
        } else {
            Message::AccountLoading
        });
        std::thread::spawn(move || {
            let config = if preview {
                PortraitConfig::new(vec![])
            } else {
                PortraitConfig::current()
            };
            let _ = tx.send(thumbnail(
                action,
                preview,
                title,
                &config,
                draft.as_deref(),
                crop,
            ));
        });
        true
    }
}

#[test]
fn crop_and_preview_use_the_same_square_without_writing() {
    let mut image = RgbaImage::from_pixel(4, 2, [0, 0, 0, 255]);
    image.put_pixel(3, 1, [255, 0, 0, 255]);
    let crop = crate::kit::Crop {
        zoom: 2.,
        x: 1.,
        y: 1.,
    };
    assert_eq!(crop.square(4, 2), (3, 1, 1));
    assert_eq!(cropped(&image, crop).get_pixel(255, 255), [255, 0, 0, 255]);
    let config = PortraitConfig::new(vec![]);
    let result = thumbnail(
        Some(PortraitChange::Save),
        true,
        "",
        &config,
        Some(&image),
        crop,
    )
    .unwrap();
    assert!(result.custom && result.image.is_some());
    let result = thumbnail(
        Some(PortraitChange::Automatic),
        true,
        "",
        &config,
        None,
        crop,
    )
    .unwrap();
    assert!(result.image.is_none());
    assert_eq!(result.status, Some(Message::AccountPreview));
}
