use color_eyre::{eyre::eyre, Result};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

#[derive(Debug)]
pub enum WatchEvent {
    Reload,
    Error(String),
}

pub struct FileWatch {
    pub path: PathBuf,
    pub events: Receiver<WatchEvent>,
    stop: Sender<()>,
}

impl Drop for FileWatch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

pub fn watch_file(path: &Path) -> Result<FileWatch> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let parent = path
        .parent()
        .ok_or_else(|| eyre!("Cannot watch a file without a parent directory"))?
        .to_owned();
    let file_name = path
        .file_name()
        .ok_or_else(|| eyre!("Cannot watch a path without a file name"))?
        .to_owned();
    let (reload_tx, reload_rx) = mpsc::channel();
    let (stop_tx, stop_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);

    let _watch_thread = thread::Builder::new()
        .name("tfscope-file-watch".to_owned())
        .spawn(move || {
            let (notify_tx, notify_rx) = mpsc::channel();
            let mut watcher: RecommendedWatcher =
                match notify::recommended_watcher(move |event: notify::Result<Event>| {
                    let _ = notify_tx.send(event);
                }) {
                    Ok(watcher) => watcher,
                    Err(error) => {
                        let _ = ready_tx.send(Err(error.to_string()));
                        return;
                    }
                };

            if let Err(error) = watcher.watch(&parent, RecursiveMode::NonRecursive) {
                let _ = ready_tx.send(Err(error.to_string()));
                return;
            }
            if ready_tx.send(Ok(())).is_err() {
                return;
            }

            loop {
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                let event = match notify_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                match event {
                    Ok(event)
                        if event.paths.iter().any(|event_path| {
                            event_path.file_name() == Some(file_name.as_os_str())
                        }) =>
                    {
                        if reload_tx.send(WatchEvent::Reload).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        if reload_tx
                            .send(WatchEvent::Error(error.to_string()))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        })?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(FileWatch {
            path,
            events: reload_rx,
            stop: stop_tx,
        }),
        Ok(Err(error)) => Err(eyre!("Failed to watch file: {error}")),
        Err(error) => Err(eyre!("File watcher failed to start: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    #[test]
    fn parent_directory_watcher_notifies_for_target_file_changes() {
        let nonce = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("tfscope-watch-test-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("plan.json");
        fs::write(&path, "{}").unwrap();

        let watch = watch_file(&path).unwrap();
        fs::write(&path, r#"{"updated":true}"#).unwrap();

        let event = watch.events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(event, WatchEvent::Reload));

        drop(watch);
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
