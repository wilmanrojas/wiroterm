use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;
use portable_pty::PtySize;
use vte::Parser;

use crate::config::settings::Theme;
use crate::terminal::emulator::Emulator;
use crate::terminal::grid::GridSnapshot;
use crate::terminal::pty::{spawn_shell, Pty};

pub struct Session {
    emulator: Arc<Mutex<Emulator>>,
    pty: Pty,
}

impl Session {
    pub fn spawn(rows: u16, cols: u16, theme: Theme, scrollback_limit: usize) -> Result<Self> {
        let (pty, reader) = spawn_shell(rows, cols, theme)?;
        let emulator = Arc::new(Mutex::new(Emulator::new(
            rows as usize,
            cols as usize,
            scrollback_limit,
        )));
        spawn_reader_thread(reader, emulator.clone());
        Ok(Self { emulator, pty })
    }

    pub fn write_input(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if let Ok(mut e) = self.emulator.lock() {
            e.reset_scroll();
        }
        self.pty.writer.write_all(bytes)?;
        self.pty.writer.flush()
    }

    pub fn scroll_view_up_page(&self) {
        if let Ok(mut e) = self.emulator.lock() {
            let step = e.page_size();
            e.scroll_view_up(step);
        }
    }

    pub fn scroll_view_down_page(&self) {
        if let Ok(mut e) = self.emulator.lock() {
            let step = e.page_size();
            e.scroll_view_down(step);
        }
    }

    pub fn reset_scroll(&self) {
        if let Ok(mut e) = self.emulator.lock() {
            e.reset_scroll();
        }
    }

    pub fn snapshot_grid(&self) -> Option<GridSnapshot> {
        let emu = self.emulator.lock().ok()?;
        Some(emu.grid().snapshot(emu.version()))
    }

    pub fn resize(&self, rows: u16, cols: u16) -> Result<()> {
        self.pty.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        if let Ok(mut emu) = self.emulator.lock() {
            emu.resize(rows as usize, cols as usize);
        }
        Ok(())
    }
}

fn spawn_reader_thread(mut reader: Box<dyn Read + Send>, emu: Arc<Mutex<Emulator>>) {
    thread::spawn(move || {
        let mut parser = Parser::new();
        let mut tmp = [0u8; 4096];
        loop {
            match reader.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut e) = emu.lock() {
                        for &b in &tmp[..n] {
                            parser.advance(&mut *e, b);
                        }
                    }
                }
            }
        }
    });
}
