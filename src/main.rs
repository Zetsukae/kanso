#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod net;
mod shortcuts;
mod state;
mod theme;
mod ui;

use std::error::Error;
use std::process::Command;
use std::time::Duration;

use winit::event_loop::EventLoop;

use app::{App, Exit};
use state::{Paths, ProfileLock};

fn main() -> Result<(), Box<dyn Error>> {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "the crypto provider was already installed")?;

    let paths = Paths::discover()?;
    let Some(lock) = ProfileLock::acquire(&paths, Duration::from_secs(3))? else {
        return Err("Kanso is already running".into());
    };
    let state = state::load(&paths)?;

    let event_loop = EventLoop::with_user_event().build()?;
    let mut app = App::new(paths, state, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;

    // Dropping the app shuts Servo down, which writes the cookies to disk.
    let exit = app.exit();
    drop(app);
    drop(lock);

    // Servo has one cookie jar per process, so a workspace is a process too.
    if exit == Exit::SwitchWorkspace {
        Command::new(std::env::current_exe()?).spawn()?;
    }
    Ok(())
}
