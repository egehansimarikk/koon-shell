//! Outlasting the monitor a component is shown on.
//!
//! The compositor closes the layer surfaces of an output that goes away
//! (cable pulled, monitor switched off, dock undocked), and iced_layershell
//! then ends `run()` without an error. A component that is always on screen
//! passes that on as [`surface_lost`], so the session script starts it again
//! on the outputs that are left.

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

struct Registry;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Registry {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Block until the compositor has an output.
fn wait() -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<Registry>(&conn).map_err(|e| e.to_string())?;
    let output = &WlOutput::interface().name;
    while !globals
        .contents()
        .with_list(|list| list.iter().any(|g| g.interface == *output))
    {
        queue
            .blocking_dispatch(&mut Registry)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The error to end `main` with after `run()` has returned: the surface is
/// gone though nobody closed it. Returns once there is an output to start
/// on again, or the compositor has ended.
pub fn surface_lost() -> Box<dyn std::error::Error> {
    match wait() {
        Ok(()) => "the output it was shown on is gone".into(),
        Err(err) => format!("the compositor is gone: {err}").into(),
    }
}
