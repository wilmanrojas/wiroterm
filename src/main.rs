mod app;
mod config;
mod terminal;
mod layout;
mod render;
mod animation;
mod input;
mod ui;
mod error;

use anyhow::Result;
use winit::event_loop::{ControlFlow, EventLoop};

fn main() -> Result<()> {
    env_logger::init();
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = app::App::new();
    event_loop.run_app(&mut app)?;
    Ok(())
}
