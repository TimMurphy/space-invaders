//! macOS: Cocoa (AppKit) window, Core Audio sound.
//!
//! The game runs its own loop on the main thread, pulling events from NSApplication each
//! frame rather than handing control to `NSApplication::run`. Key events are taken out
//! before AppKit sees them (so unhandled keys don't beep). Frames are composed in memory,
//! wrapped in a Core Graphics image and set as the content view's layer contents.

mod audio;

pub use audio::run_audio;

use super::{Key, Keys, Result, Window};
use crate::video;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSCursor, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

pub fn open_window(title: &str, requested: Option<&str>) -> Result<Box<dyn Window>> {
    if requested.is_some() {
        eprintln!("space-invaders: --backend only applies on Linux; ignoring it");
    }
    Ok(Box::new(MacWindow::open(title)?))
}

/// Maps a macOS virtual key code (a physical key position) to a game control.
fn keycode_key(code: u16) -> Option<Key> {
    // kVK_ANSI_* / kVK_* values from Carbon's Events.h.
    match code {
        0x2B => Some(Key::Left),   // kVK_ANSI_Comma
        0x2F => Some(Key::Right),  // kVK_ANSI_Period
        0x31 => Some(Key::Fire),   // kVK_Space
        0x22 => Some(Key::Coin),   // kVK_ANSI_I
        0x01 => Some(Key::Start1), // kVK_ANSI_S
        0x02 => Some(Key::Start2), // kVK_ANSI_D
        0x35 => Some(Key::Quit),   // kVK_Escape
        _ => None,
    }
}

const KVK_ANSI_Q: u16 = 0x0C;

// Core Graphics, declared directly: just enough to wrap a pixel buffer in an image.
type CGRef = *mut c_void;
type ReleaseData = unsafe extern "C" fn(info: *mut c_void, data: *const c_void, size: usize);
const K_CG_IMAGE_ALPHA_NONE_SKIP_FIRST: u32 = 6;
const K_CG_BITMAP_BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> CGRef;
    fn CGColorSpaceRelease(space: CGRef);
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: Option<ReleaseData>,
    ) -> CGRef;
    fn CGDataProviderRelease(provider: CGRef);
    #[allow(clippy::too_many_arguments)]
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: CGRef,
        bitmap_info: u32,
        provider: CGRef,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> CGRef;
    fn CGImageRelease(image: CGRef);
}

/// Frame buffers Core Graphics has finished with, ready for reuse.
type Pool = Arc<Mutex<Vec<Vec<u32>>>>;

/// Owned by a data provider; hands its buffer back to the pool on release.
struct Frame {
    pixels: Vec<u32>,
    pool: Pool,
}

unsafe extern "C" fn release_frame(info: *mut c_void, _data: *const c_void, _size: usize) {
    // SAFETY: `info` is the Box<Frame> leaked in present(), released exactly once.
    let frame = unsafe { Box::from_raw(info.cast::<Frame>()) };
    let mut pool = frame.pool.lock().unwrap_or_else(|e| e.into_inner());
    if pool.len() < 3 {
        pool.push(frame.pixels);
    }
}

pub struct MacWindow {
    app: Retained<NSApplication>,
    window: Retained<NSWindow>,
    color_space: CGRef,
    pool: Pool,
    keys: Keys,
    closed: bool,
}

impl MacWindow {
    fn open(title: &str) -> Result<Self> {
        let mtm = MainThreadMarker::new().ok_or("the game must run on the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();

        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(448.0, 512.0));
        // SAFETY: standard initialiser on a freshly allocated window.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // We own the window; don't let AppKit free it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(title));
        window.setBackgroundColor(Some(&NSColor::blackColor()));
        window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        let view = window.contentView().ok_or("window has no content view")?;
        view.setWantsLayer(true);
        window.center();
        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        // Native fullscreen: its own Space, with no title bar or borders.
        window.toggleFullScreen(None);
        NSCursor::hide();

        // SAFETY: plain CF-style constructor; released in Drop.
        let color_space = unsafe { CGColorSpaceCreateDeviceRGB() };
        Ok(MacWindow {
            app,
            window,
            color_space,
            pool: Arc::new(Mutex::new(Vec::new())),
            keys: Keys::default(),
            closed: false,
        })
    }

    fn handle_key(&mut self, event: &NSEvent, down: bool) -> bool {
        let code = event.keyCode();
        let command = event
            .modifierFlags()
            .contains(NSEventModifierFlags::Command);
        if command {
            // There's no menu bar to provide Cmd+Q, so handle it here.
            if down && code == KVK_ANSI_Q {
                self.closed = true;
            }
            return false; // let AppKit have other shortcuts
        }
        if let Some(k) = keycode_key(code) {
            self.keys.set(k, down);
        }
        true
    }
}

impl Window for MacWindow {
    fn pump(&mut self) -> Result<Option<Keys>> {
        let past = NSDate::distantPast();
        // SAFETY: reading an immutable framework constant.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) = self.app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&past),
            mode,
            true,
        ) {
            let consumed = match event.r#type() {
                NSEventType::KeyDown => self.handle_key(&event, true),
                NSEventType::KeyUp => self.handle_key(&event, false),
                _ => false,
            };
            if !consumed {
                self.app.sendEvent(&event);
            }
        }
        self.app.updateWindows();
        // Releases while in the background never arrive, so forget everything.
        if !self.app.isActive() {
            self.keys = Keys::default();
        }
        if !self.window.isVisible() && !self.window.isMiniaturized() {
            self.closed = true;
        }
        Ok((!self.closed).then_some(self.keys))
    }

    fn present(&mut self, px: &[u8]) -> Result<()> {
        let Some(view) = self.window.contentView() else {
            return Ok(());
        };
        let scale = self.window.backingScaleFactor();
        let size = view.bounds().size;
        let w = (size.width * scale).round() as usize;
        let h = (size.height * scale).round() as usize;
        if w == 0 || h == 0 {
            return Ok(());
        }
        let mut pixels = self
            .pool
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop()
            .unwrap_or_default();
        pixels.resize(w * h, 0);
        video::compose(px, &mut pixels, w, h, w);

        let bytes = w * h * 4;
        let data = pixels.as_ptr().cast::<c_void>();
        let frame = Box::into_raw(Box::new(Frame {
            pixels,
            pool: self.pool.clone(),
        }));
        // SAFETY: the provider owns `frame` (and so the pixel data) until it calls
        // release_frame; the image retains the provider, and the layer retains the image.
        unsafe {
            let provider =
                CGDataProviderCreateWithData(frame.cast(), data, bytes, Some(release_frame));
            if provider.is_null() {
                drop(Box::from_raw(frame));
                return Err("CGDataProviderCreateWithData failed".into());
            }
            let image = CGImageCreate(
                w,
                h,
                8,
                32,
                w * 4,
                self.color_space,
                K_CG_IMAGE_ALPHA_NONE_SKIP_FIRST | K_CG_BITMAP_BYTE_ORDER_32_LITTLE,
                provider,
                std::ptr::null(),
                false,
                0,
            );
            CGDataProviderRelease(provider);
            if image.is_null() {
                return Err("CGImageCreate failed".into());
            }
            let layer: *mut AnyObject = msg_send![&*view, layer];
            if !layer.is_null() {
                let _: () = msg_send![layer, setContentsScale: scale];
                let _: () = msg_send![layer, setContents: image.cast::<AnyObject>()];
            }
            CGImageRelease(image);
            // Show it now rather than at the next run loop turn.
            let _: () = msg_send![class!(CATransaction), flush];
        }
        Ok(())
    }
}

impl Drop for MacWindow {
    fn drop(&mut self) {
        NSCursor::unhide();
        self.window.close();
        // SAFETY: created in open(), released once.
        unsafe { CGColorSpaceRelease(self.color_space) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycodes_match_spec_keys() {
        assert_eq!(keycode_key(0x2B), Some(Key::Left));
        assert_eq!(keycode_key(0x2F), Some(Key::Right));
        assert_eq!(keycode_key(0x31), Some(Key::Fire));
        assert_eq!(keycode_key(0x22), Some(Key::Coin));
        assert_eq!(keycode_key(0x01), Some(Key::Start1));
        assert_eq!(keycode_key(0x02), Some(Key::Start2));
        assert_eq!(keycode_key(0x35), Some(Key::Quit));
        assert_eq!(keycode_key(0x00), None); // A
    }
}
