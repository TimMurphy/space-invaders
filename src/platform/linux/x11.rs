//! X11 window, written directly against the X protocol.
//!
//! Frames are composed in a shared-memory segment the X server reads from (MIT-SHM).
//! Servers without MIT-SHM get the frame sent over the socket in strips instead.

use super::evdev_key;
use crate::platform::{Keys, Result, Window};
use crate::video;
use std::os::fd::AsRawFd;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle, VisualClass, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// X keycodes are Linux evdev codes plus 8.
const EVDEV_OFFSET: u32 = 8;

struct ShmBuffer {
    seg: shm::Seg,
    ptr: *mut u32,
    bytes: usize,
}

pub struct X11Window {
    conn: RustConnection,
    win: u32,
    gc: u32,
    depth: u8,
    width: u16,
    height: u16,
    shm_supported: bool,
    shm: Option<ShmBuffer>,
    fallback: Vec<u32>,
    keys: Keys,
    wm_protocols: u32,
    wm_delete: u32,
}

impl X11Window {
    pub fn open(title: &str) -> Result<Self> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let screen = conn.setup().roots[screen_num].clone();
        let depth = screen.root_depth;

        // Frames are written as 32-bit 0x00RRGGBB pixels, so insist on a matching display.
        let bpp_ok = conn
            .setup()
            .pixmap_formats
            .iter()
            .any(|f| f.depth == depth && f.bits_per_pixel == 32);
        let visual_ok = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == screen.root_visual)
            .is_some_and(|v| {
                v.class == VisualClass::TRUE_COLOR
                    && v.red_mask == 0xFF0000
                    && v.green_mask == 0x00FF00
                    && v.blue_mask == 0x0000FF
            });
        if !(bpp_ok && visual_ok && (depth == 24 || depth == 32)) {
            return Err("X11: the display must use 24-bit true colour".into());
        }

        let atom =
            |name: &[u8]| -> Result<u32> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        let wm_protocols = atom(b"WM_PROTOCOLS")?;
        let wm_delete = atom(b"WM_DELETE_WINDOW")?;
        let net_wm_state = atom(b"_NET_WM_STATE")?;
        let fullscreen = atom(b"_NET_WM_STATE_FULLSCREEN")?;
        let net_wm_name = atom(b"_NET_WM_NAME")?;
        let utf8 = atom(b"UTF8_STRING")?;

        let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);
        let win = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .background_pixel(screen.black_pixel)
                .event_mask(
                    EventMask::KEY_PRESS
                        | EventMask::KEY_RELEASE
                        | EventMask::STRUCTURE_NOTIFY
                        | EventMask::FOCUS_CHANGE
                        | EventMask::EXPOSURE,
                ),
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        )?;
        conn.change_property8(PropMode::REPLACE, win, net_wm_name, utf8, title.as_bytes())?;
        conn.change_property32(
            PropMode::REPLACE,
            win,
            wm_protocols,
            AtomEnum::ATOM,
            &[wm_delete],
        )?;
        // Ask the window manager for fullscreen before mapping (no title bar or borders).
        conn.change_property32(
            PropMode::REPLACE,
            win,
            net_wm_state,
            AtomEnum::ATOM,
            &[fullscreen],
        )?;

        // Hide the mouse pointer with a blank 1x1 cursor.
        let pix = conn.generate_id()?;
        conn.create_pixmap(1, pix, win, 1, 1)?;
        let pix_gc = conn.generate_id()?;
        conn.create_gc(pix_gc, pix, &CreateGCAux::new().foreground(0))?;
        conn.poly_fill_rectangle(
            pix,
            pix_gc,
            &[Rectangle {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            }],
        )?;
        let cursor = conn.generate_id()?;
        conn.create_cursor(cursor, pix, pix, 0, 0, 0, 0, 0, 0, 0, 0)?;
        conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().cursor(cursor))?;
        conn.free_gc(pix_gc)?;
        conn.free_pixmap(pix)?;

        let gc = conn.generate_id()?;
        conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;

        // Without this, a held key sends fake release/press pairs, which would re-fire.
        if conn
            .extension_information(xkb::X11_EXTENSION_NAME)?
            .is_some()
        {
            conn.xkb_use_extension(1, 0)?.reply()?;
            conn.xkb_per_client_flags(
                xkb::ID::USE_CORE_KBD.into(),
                xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
                xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
                0u32.into(),
                0u32.into(),
                0u32.into(),
            )?
            .reply()?;
        }

        conn.map_window(win)?;
        // Some window managers only honour fullscreen requests made after mapping.
        let msg = ClientMessageEvent::new(32, win, net_wm_state, [1, fullscreen, 0, 1, 0]);
        conn.send_event(
            false,
            screen.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            msg,
        )?;
        conn.flush()?;

        let shm_supported = conn
            .extension_information(shm::X11_EXTENSION_NAME)?
            .is_some()
            && conn
                .shm_query_version()?
                .reply()
                .is_ok_and(|v| (v.major_version, v.minor_version) >= (1, 2));

        Ok(X11Window {
            conn,
            win,
            gc,
            depth,
            width,
            height,
            shm_supported,
            shm: None,
            fallback: Vec::new(),
            keys: Keys::default(),
            wm_protocols,
            wm_delete,
        })
    }

    fn free_shm(&mut self) -> Result<()> {
        if let Some(b) = self.shm.take() {
            self.conn.shm_detach(b.seg)?;
            // SAFETY: ptr/bytes came from a successful mmap in make_shm.
            unsafe { libc::munmap(b.ptr.cast(), b.bytes) };
        }
        Ok(())
    }

    fn make_shm(&mut self) -> Result<()> {
        self.free_shm()?;
        let bytes = self.width as usize * self.height as usize * 4;
        let seg = self.conn.generate_id()?;
        let reply = self
            .conn
            .shm_create_segment(seg, bytes as u32, false)?
            .reply()?;
        // SAFETY: mapping a fresh shared-memory fd the server just created for us.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                reply.shm_fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            self.conn.shm_detach(seg)?;
            return Err("X11: mmap of shared memory failed".into());
        }
        self.shm = Some(ShmBuffer {
            seg,
            ptr: ptr.cast(),
            bytes,
        });
        Ok(())
    }

    fn present_shm(&mut self, px: &[u8]) -> Result<()> {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.shm.as_ref().is_none_or(|b| b.bytes != w * h * 4) {
            self.make_shm()?;
        }
        let b = self.shm.as_ref().expect("shm buffer was just created");
        // SAFETY: the mapping is w*h*4 bytes, page aligned, and the server is not reading
        // it: the previous frame's put was completed by the round trip below.
        let out = unsafe { std::slice::from_raw_parts_mut(b.ptr, w * h) };
        video::compose(px, out, w, h, w);
        self.conn.shm_put_image(
            self.win,
            self.gc,
            self.width,
            self.height,
            0,
            0,
            self.width,
            self.height,
            0,
            0,
            self.depth,
            ImageFormat::Z_PIXMAP.into(),
            false,
            b.seg,
            0,
        )?;
        // Wait for the server to finish with the buffer before it is reused.
        self.conn.get_input_focus()?.reply()?;
        Ok(())
    }

    fn present_socket(&mut self, px: &[u8]) -> Result<()> {
        let (w, h) = (self.width as usize, self.height as usize);
        self.fallback.resize(w * h, 0);
        video::compose(px, &mut self.fallback, w, h, w);
        let max_rows = ((self.conn.maximum_request_bytes() - 64) / (w * 4)).max(1);
        for (i, strip) in self.fallback.chunks(w * max_rows).enumerate() {
            let rows = strip.len() / w;
            let bytes: Vec<u8> = strip.iter().flat_map(|p| p.to_ne_bytes()).collect();
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                self.width,
                rows as u16,
                0,
                (i * max_rows) as i16,
                0,
                self.depth,
                &bytes,
            )?;
        }
        self.conn.flush()?;
        Ok(())
    }
}

impl Window for X11Window {
    fn pump(&mut self) -> Result<Option<Keys>> {
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                Event::KeyPress(e) => {
                    if let Some(k) = evdev_key((e.detail as u32).wrapping_sub(EVDEV_OFFSET)) {
                        self.keys.set(k, true);
                    }
                }
                Event::KeyRelease(e) => {
                    if let Some(k) = evdev_key((e.detail as u32).wrapping_sub(EVDEV_OFFSET)) {
                        self.keys.set(k, false);
                    }
                }
                // Keys released while unfocused never arrive, so forget everything.
                Event::FocusOut(_) => self.keys = Keys::default(),
                Event::ConfigureNotify(e) => {
                    self.width = e.width;
                    self.height = e.height;
                }
                Event::ClientMessage(e) => {
                    if e.type_ == self.wm_protocols && e.data.as_data32()[0] == self.wm_delete {
                        return Ok(None);
                    }
                }
                Event::DestroyNotify(_) => return Ok(None),
                _ => {}
            }
        }
        Ok(Some(self.keys))
    }

    fn present(&mut self, px: &[u8]) -> Result<()> {
        if self.width == 0 || self.height == 0 {
            return Ok(());
        }
        if self.shm_supported {
            match self.present_shm(px) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("space-invaders: X11 shared memory failed ({e}); using the socket");
                    self.shm_supported = false;
                    let _ = self.free_shm();
                }
            }
        }
        self.present_socket(px)
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        let _ = self.free_shm();
        let _ = self.conn.destroy_window(self.win);
        let _ = self.conn.flush();
    }
}
