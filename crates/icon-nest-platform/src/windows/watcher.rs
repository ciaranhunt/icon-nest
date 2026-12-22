//! Bounded background watcher for Explorer, desktop items, and display changes.

use std::collections::{BTreeMap, HashMap};
use std::thread;
use std::time::Duration;

use async_channel::Sender;
use icon_nest_domain::{DesktopEvent, DesktopItem, ItemRename, ItemsChanged, MonitorSnapshot};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
};
use windows::core::PCWSTR;

use super::monitors;
use super::shell_items;
use super::takeover;

const POLL_INTERVAL: Duration = Duration::from_millis(800);

type FileIdentity = (u32, u64);

pub(super) fn spawn(sender: Sender<DesktopEvent>) {
    let _ = thread::Builder::new()
        .name("icon-nest-shell-watch".to_owned())
        .spawn(move || watch_loop(sender));
}

fn watch_loop(sender: Sender<DesktopEvent>) {
    let mut icons_enabled = takeover::desktop_icons_enabled();
    let mut last_listview = takeover::desktop_listview_key();
    let mut last_items: Option<BTreeMap<String, DesktopItem>> = None;
    let mut last_file_ids: HashMap<String, Option<FileIdentity>> = HashMap::new();
    let mut last_monitors: Option<Vec<MonitorSnapshot>> = None;

    while !sender.is_closed() {
        let visible = takeover::desktop_icons_enabled();
        if visible != icons_enabled {
            emit(&sender, DesktopEvent::DesktopVisibilityChanged { visible });
            icons_enabled = visible;
        }
        let current_listview = takeover::desktop_listview_key();
        if current_listview.is_some() && current_listview != last_listview {
            emit(&sender, DesktopEvent::ExplorerRestarted);
            last_items = None;
            last_file_ids.clear();
        }
        last_listview = current_listview;

        if let Ok(current_monitors) = monitors::enumerate_monitors() {
            let changed = last_monitors
                .as_ref()
                .is_some_and(|previous| previous != &current_monitors);
            if changed {
                emit(&sender, DesktopEvent::DisplaysChanged);
            }
            last_monitors = Some(current_monitors);
        }

        if let Ok(items) = super::workers::shell(5, shell_items::enumerate_desktop_items) {
            let current: BTreeMap<String, DesktopItem> = items
                .into_iter()
                .map(|item| (item.id.clone(), item))
                .collect();
            let current_file_ids: HashMap<String, Option<FileIdentity>> = current
                .iter()
                .map(|(id, item)| (id.clone(), file_identity(&item.parsing_name)))
                .collect();
            if let Some(previous) = &last_items {
                let changes = diff_items(previous, &current, &last_file_ids, &current_file_ids);
                if !changes.is_empty() {
                    emit(&sender, DesktopEvent::ItemsChanged(changes));
                }
            }
            if last_items.is_none() {
                // Reconcile mutations between the initial scan and watcher startup.
                emit(&sender, DesktopEvent::SnapshotInvalidated);
            }
            last_items = Some(current);
            last_file_ids = current_file_ids;
        }

        thread::sleep(POLL_INTERVAL);
    }
}

fn diff_items(
    previous: &BTreeMap<String, DesktopItem>,
    current: &BTreeMap<String, DesktopItem>,
    previous_file_ids: &HashMap<String, Option<FileIdentity>>,
    current_file_ids: &HashMap<String, Option<FileIdentity>>,
) -> ItemsChanged {
    let mut changes = ItemsChanged::default();
    for (id, item) in current {
        match previous.get(id) {
            Some(old) if old != item => changes.updated.push(item.clone()),
            None => changes.added.push(item.clone()),
            Some(_) => {}
        }
    }
    changes.removed = previous
        .keys()
        .filter(|id| !current.contains_key(*id))
        .cloned()
        .collect();

    // A filesystem rename changes the PIDL (and therefore ItemId) while the
    // volume serial and file index remain stable. Pair those removals/additions
    // so layout membership and order migrate to the renamed project.
    let mut renamed_added = Vec::new();
    let mut renamed_removed = Vec::new();
    for removed_id in &changes.removed {
        let Some(old_file_id) = previous_file_ids.get(removed_id).copied().flatten() else {
            continue;
        };
        let Some(new_item) = changes.added.iter().find(|candidate| {
            !renamed_added.contains(&candidate.id)
                && current_file_ids.get(&candidate.id).copied().flatten() == Some(old_file_id)
        }) else {
            continue;
        };
        changes.renamed.push(ItemRename {
            old_id: removed_id.clone(),
            new_id: new_item.id.clone(),
            item: new_item.clone(),
        });
        renamed_removed.push(removed_id.clone());
        renamed_added.push(new_item.id.clone());
    }
    changes.removed.retain(|id| !renamed_removed.contains(id));
    changes
        .added
        .retain(|item| !renamed_added.contains(&item.id));
    changes
}

fn file_identity(parsing_name: &str) -> Option<FileIdentity> {
    if !std::path::Path::new(parsing_name).is_absolute() {
        return None;
    }
    let wide: Vec<u16> = parsing_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 path. Sharing all access
    // modes lets the watcher inspect files that Explorer or other apps hold
    // open, and `FILE_FLAG_BACKUP_SEMANTICS` permits inspecting folders.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS
                | windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` is a live file or directory handle and `info` is a
    // writable output structure.
    let read_result = unsafe { GetFileInformationByHandle(handle, &mut info) };
    // SAFETY: This function owns `handle` and closes it exactly once.
    unsafe {
        let _ = CloseHandle(handle);
    }
    read_result.ok()?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    // Several hard links share an index, so a rename cannot be inferred.
    (index != 0 && info.nNumberOfLinks == 1).then_some((info.dwVolumeSerialNumber, index))
}

fn emit(sender: &Sender<DesktopEvent>, event: DesktopEvent) {
    // This dedicated producer may wait for capacity. Retrying try_send into
    // the same full queue would silently lose even the invalidation event.
    let _ = sender.send_blocking(event);
}
