use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};

use crate::error::AppResult;
use crate::ports::{FileWatcher, WatchGuard};

struct Guard(#[allow(dead_code)] RecommendedWatcher);
impl WatchGuard for Guard {}

#[derive(Default)]
pub struct NotifyWatcher;

impl FileWatcher for NotifyWatcher {
    fn watch(
        &self,
        dir: &Path,
        on_change: Box<dyn Fn(PathBuf) + Send>,
    ) -> AppResult<Box<dyn WatchGuard>> {
        let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                for p in ev.paths {
                    on_change(p);
                }
            }
        })?;
        w.watch(dir, RecursiveMode::Recursive)?;
        Ok(Box::new(Guard(w)))
    }
}
