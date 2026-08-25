//! Dedicated light computation thread.
//!
//! Minecraft computes light on the integrated server's thread; the client
//! render thread only uploads completed meshes. metavox's render thread was
//! running `SharedWorld::light_new_column` (~6 ms/column) inline during chunk
//! streaming, which visibly dropped the frame rate while the world filled.
//! This module moves sky/block light propagation onto its own background
//! thread: the render thread integrates a column (cheap bookkeeping), marks it
//! "pending light", and the light worker lights it — the mesh submit loop
//! simply defers sections whose column is still pending.

use std::collections::HashSet;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};

use metavox_render::shared::SharedWorld;

/// Shared bookkeeping between the render thread and the light worker.
pub struct LightWorker {
    /// Columns whose light is still being computed (render thread adds,
    /// worker removes). Mesh submission skips sections of pending columns.
    pub pending: Arc<Mutex<HashSet<(i32, i32)>>>,
    tx: Option<mpsc::Sender<(i32, i32)>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl LightWorker {
    /// Spawn the worker. `shared` is the world the columns are integrated into.
    pub fn spawn(shared: Arc<RwLock<SharedWorld>>) -> Self {
        let (tx, rx) = mpsc::channel::<(i32, i32)>();
        let pending = Arc::new(Mutex::new(HashSet::new()));
        let pending_clone = Arc::clone(&pending);
        let handle = std::thread::Builder::new()
            .name("Light".to_string())
            .spawn(move || {
                let mut dbg_last = std::time::Instant::now();
                while let Ok((cx, cz)) = rx.recv() {
                    let t0 = std::time::Instant::now();
                    let mut sw = shared.write().unwrap();
                    sw.light_new_column(cx, cz);
                    drop(sw);
                    if std::env::var("METAVOX_LIGHT_DEBUG").is_ok()
                        && (t0.elapsed().as_millis() > 20 || dbg_last.elapsed().as_secs() >= 5)
                    {
                        eprintln!(
                            "[LIGHT] col=({cx},{cz}) took={:.1}ms",
                            t0.elapsed().as_secs_f64() * 1000.0
                        );
                        dbg_last = std::time::Instant::now();
                    }
                    pending_clone.lock().unwrap().remove(&(cx, cz));
                }
            })
            .expect("failed to spawn light worker");
        Self { pending, tx: Some(tx), handle: Some(handle) }
    }

    /// Enqueue a freshly integrated column for lighting (no-op if the worker
    /// is stopped).
    pub fn enqueue(&self, cx: i32, cz: i32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send((cx, cz));
        }
    }

    /// True while the column's light is still being computed.
    pub fn is_pending(&self, cx: i32, cz: i32) -> bool {
        self.pending.lock().unwrap().contains(&(cx, cz))
    }

    /// Stop the worker (joins the thread). Must be called before the shared
    /// world is dropped.
    pub fn stop(&mut self) {
        // Dropping the sender unblocks the worker's `recv()`, letting it exit.
        self.tx = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
