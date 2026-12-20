//! Wayland window, written directly against the Wayland protocol (core + xdg-shell).
//!
//! The window is a fullscreen xdg toplevel with no decorations. Frames are composed into
//! one of two shared-memory buffers; a buffer is only reused once the compositor has
//! released it. Keys arrive as Linux evdev codes, which are physical key positions.

use super::evdev_key;
use crate::platform::{Keys, Result, Window};
use crate::video;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const BUFFERS: usize = 2;

struct Output {
    output: wl_output::WlOutput,
    scale: i32,
    /// Current mode size in pixels.
    mode: (i32, i32),
}

#[derive(Default)]
struct State {
    keys: Keys,
    closed: bool,
    configured: bool,
    /// Size from the latest toplevel configure, applied on the surface configure.
    pending_size: (i32, i32),
    /// Surface size in logical (scaled) units.
    size: (i32, i32),
    outputs: Vec<Output>,
    /// Output the surface is on, if the compositor has said.
    entered: Option<wayland_client::backend::ObjectId>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    /// Whether each buffer is held by the compositor.
    busy: [bool; BUFFERS],
}

impl State {
    fn current_output(&self) -> Option<&Output> {
        let id = self.entered.as_ref();
        self.outputs
            .iter()
            .find(|o| Some(&o.output.id()) == id)
            .or(self.outputs.first())
    }

    fn scale(&self) -> i32 {
        self.current_output().map_or(1, |o| o.scale.max(1))
    }
}

struct ShmBuffer {
    buffer: wl_buffer::WlBuffer,
    pool: wl_shm_pool::WlShmPool,
    ptr: *mut u32,
    bytes: usize,
    size: (i32, i32),
}

impl ShmBuffer {
    fn new(
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<State>,
        index: usize,
        (w, h): (i32, i32),
    ) -> Result<Self> {
        let bytes = w as usize * h as usize * 4;
        // SAFETY: plain syscalls; the fd is owned immediately and the mapping checked.
        let fd = unsafe {
            let raw = libc::memfd_create(c"space-invaders".as_ptr(), libc::MFD_CLOEXEC);
            if raw < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            OwnedFd::from_raw_fd(raw)
        };
        if unsafe { libc::ftruncate(fd.as_raw_fd(), bytes as libc::off_t) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().into());
        }
        let pool = shm.create_pool(fd.as_fd(), bytes as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, index);
        Ok(ShmBuffer {
            buffer,
            pool,
            ptr: ptr.cast(),
            bytes,
            size: (w, h),
        })
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the mapping is `bytes` long and page aligned, and the compositor isn't
        // reading it: callers only use buffers it has released.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.bytes / 4) }
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
        // SAFETY: ptr/bytes came from a successful mmap.
        unsafe { libc::munmap(self.ptr.cast(), self.bytes) };
    }
}

pub struct WaylandWindow {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    _xdg_surface: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
    buffers: Vec<ShmBuffer>,
}

impl WaylandWindow {
    pub fn open(title: &str) -> Result<Self> {
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let qh = queue.handle();

        // v4 for damage_buffer.
        let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=6, ())?;
        let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ())?;
        let wm_base: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=6, ())?;
        let _seat: wl_seat::WlSeat = globals.bind(&qh, 1..=8, ())?;

        let mut state = State::default();
        // Outputs (v2+ for scale) tell us the screen size and HiDPI scale.
        let outputs: Vec<(u32, u32)> = globals.contents().with_list(|list| {
            list.iter()
                .filter(|g| g.interface == wl_output::WlOutput::interface().name)
                .map(|g| (g.name, g.version))
                .collect()
        });
        for (name, version) in outputs {
            if version >= 2 {
                let output = globals.registry().bind(name, version.min(4), &qh, ());
                state.outputs.push(Output {
                    output,
                    scale: 1,
                    mode: (0, 0),
                });
            }
        }

        let surface = compositor.create_surface(&qh, ());
        let xdg = wm_base.get_xdg_surface(&surface, &qh, ());
        let toplevel = xdg.get_toplevel(&qh, ());
        toplevel.set_title(title.into());
        toplevel.set_app_id("space-invaders".into());
        toplevel.set_fullscreen(None);
        surface.commit();

        while !state.configured && !state.closed {
            queue.blocking_dispatch(&mut state)?;
        }

        Ok(WaylandWindow {
            conn,
            queue,
            qh,
            state,
            shm,
            surface,
            _xdg_surface: xdg,
            toplevel,
            buffers: Vec::new(),
        })
    }

    /// Buffer size in pixels.
    fn buffer_size(&self) -> (i32, i32) {
        let scale = self.state.scale();
        match self.state.size {
            (w, h) if w > 0 && h > 0 => (w * scale, h * scale),
            // The compositor left the size to us: fill the output.
            _ => self.state.current_output().map_or((1280, 720), |o| o.mode),
        }
    }
}

impl Window for WaylandWindow {
    fn pump(&mut self) -> Result<Option<Keys>> {
        self.queue.dispatch_pending(&mut self.state)?;
        let _ = self.queue.flush();
        if let Some(guard) = self.queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd, zero timeout.
            if unsafe { libc::poll(&mut pfd, 1, 0) } > 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        self.queue.dispatch_pending(&mut self.state)?;
        Ok((!self.state.closed).then_some(self.state.keys))
    }

    fn present(&mut self, px: &[u8]) -> Result<()> {
        let (w, h) = self.buffer_size();
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        if self.buffers.first().is_none_or(|b| b.size != (w, h)) {
            self.buffers.clear();
            self.state.busy = [false; BUFFERS];
            for i in 0..BUFFERS {
                self.buffers
                    .push(ShmBuffer::new(&self.shm, &self.qh, i, (w, h))?);
            }
        }
        // Both buffers still on screen: drop this frame rather than wait.
        let Some(i) = (0..BUFFERS).find(|&i| !self.state.busy[i]) else {
            return Ok(());
        };
        let buf = &mut self.buffers[i];
        video::compose(px, buf.pixels(), w as usize, h as usize, w as usize);
        self.surface.set_buffer_scale(self.state.scale());
        self.surface.attach(Some(&buf.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, w, h);
        self.surface.commit();
        self.state.busy[i] = true;
        match self.conn.flush() {
            Ok(()) => Ok(()),
            Err(wayland_client::backend::WaylandError::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for WaylandWindow {
    fn drop(&mut self) {
        self.buffers.clear();
        self.toplevel.destroy();
        let _ = self.conn.flush();
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Outputs plugged in later are ignored; the game stays on the one it started on.
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);

impl Dispatch<wl_buffer::WlBuffer, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event
            && let Some(b) = state.busy.get_mut(*index)
        {
            *b = false;
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_surface::Event::Enter { output } => state.entered = Some(output.id()),
            wl_surface::Event::Leave { output } if state.entered == Some(output.id()) => {
                state.entered = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = state.outputs.iter_mut().find(|o| &o.output == output) else {
            return;
        };
        match event {
            wl_output::Event::Scale { factor } => o.scale = factor,
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => {
                o.mode = (width, height);
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            state.size = state.pending_size;
            state.configured = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                state.pending_size = (width, height);
            }
            xdg_toplevel::Event::Close => state.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            let has_kbd = caps.contains(wl_seat::Capability::Keyboard);
            if has_kbd && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            } else if !has_kbd {
                state.keyboard = None;
                state.keys = Keys::default();
            }
            let has_ptr = caps.contains(wl_seat::Capability::Pointer);
            if has_ptr && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            } else if !has_ptr {
                state.pointer = None;
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            // Wayland key codes are evdev codes. The keymap fd is closed when dropped;
            // keys are matched by position, so the layout isn't needed.
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(ks),
                ..
            } => {
                if let Some(k) = evdev_key(key) {
                    state.keys.set(k, ks == wl_keyboard::KeyState::Pressed);
                }
            }
            wl_keyboard::Event::Enter { keys, .. } => {
                // Keys already held when focus arrives, as native-endian u32 codes.
                state.keys = Keys::default();
                for code in keys.as_chunks::<4>().0 {
                    if let Some(k) = evdev_key(u32::from_ne_bytes(*code)) {
                        state.keys.set(k, true);
                    }
                }
            }
            wl_keyboard::Event::Leave { .. } => state.keys = Keys::default(),
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        _: &mut Self,
        pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Hide the pointer over the game.
        if let wl_pointer::Event::Enter { serial, .. } = event {
            pointer.set_cursor(serial, None, 0, 0);
        }
    }
}
