pub(super) struct Monitor {
    #[cfg(target_os = "linux")]
    x11: Option<X11>,
}

impl Monitor {
    pub(super) fn new(backend: &str) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = backend;
        Self {
            #[cfg(target_os = "linux")]
            x11: (backend == "Linux · X11").then(X11::new).flatten(),
        }
    }

    pub(super) fn supported(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.x11.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        true
    }

    pub(super) fn version(&mut self) -> Option<u64> {
        #[cfg(target_os = "linux")]
        {
            let version = self.x11.as_mut()?.version();
            if version.is_none() {
                self.x11 = None;
            }
            version
        }
        #[cfg(not(target_os = "linux"))]
        super::window::clipboard_version()
    }
}

#[cfg(target_os = "linux")]
struct X11 {
    connection: x11rb::rust_connection::RustConnection,
    sequence: u64,
}

#[cfg(target_os = "linux")]
impl X11 {
    fn new() -> Option<Self> {
        use x11rb::{
            connection::Connection as _,
            protocol::{
                xfixes::{ConnectionExt as _, SelectionEventMask},
                xproto::ConnectionExt as _,
            },
        };
        let (connection, screen) = x11rb::connect(None).ok()?;
        connection.xfixes_query_version(2, 0).ok()?.reply().ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let selection = connection
            .intern_atom(false, b"CLIPBOARD")
            .ok()?
            .reply()
            .ok()?
            .atom;
        connection
            .xfixes_select_selection_input(
                root,
                selection,
                SelectionEventMask::SET_SELECTION_OWNER
                    | SelectionEventMask::SELECTION_WINDOW_DESTROY
                    | SelectionEventMask::SELECTION_CLIENT_CLOSE,
            )
            .ok()?
            .check()
            .ok()?;
        Some(Self {
            connection,
            sequence: 1,
        })
    }

    fn version(&mut self) -> Option<u64> {
        use x11rb::connection::Connection as _;
        while let Some(event) = self.connection.poll_for_event().ok()? {
            if matches!(event, x11rb::protocol::Event::XfixesSelectionNotify(_)) {
                self.sequence = self.sequence.wrapping_add(1);
            }
        }
        Some(self.sequence)
    }
}
