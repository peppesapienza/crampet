use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::Checkout;
use crate::files::{
    blocking, entry_names, modification_date, remove_item, with_exclusive_lock_if_free,
};

impl Checkout {
    /// Removes the builds of the project's other checkouts that are gone or forgotten: not built
    /// for `max_age` (by when `root_record` was last written, or, for a folder with none, when its
    /// lock was created; a folder with neither was never built), or whose recorded root no longer
    /// exists (a removed worktree). A checkout whose lock is held, so one being built, is left
    /// alone, as are files in `folder` that no checkout owns. Best effort: what can't be removed
    /// stays for the next build.
    pub(crate) async fn prune_others(&self, max_age: Duration) {
        let others: BTreeSet<String> = entry_names(&self.folder)
            .iter()
            .filter_map(|file| Checkout::owning(file, &self.folder))
            .map(|checkout| checkout.name)
            .filter(|name| *name != self.name)
            .collect();
        for name in others {
            let checkout = Checkout::named(&name, &self.folder);
            if !checkout.is_unused(max_age, true) {
                continue;
            }
            // Held while removing, so a build can't start in what's being removed, and checked
            // again as a build may have just finished. Taking the lock creates it if it was
            // missing: that new file says nothing about when the checkout was built.
            let had_lock = checkout.lock().exists();
            let lock = checkout.lock();
            let _ = with_exclusive_lock_if_free(&lock, || async {
                if checkout.is_unused(max_age, had_lock) {
                    let checkout = checkout.clone();
                    blocking(move || checkout.remove_everything()).await;
                }
                Ok(())
            })
            .await;
        }
    }

    /// Removes all the checkout's files, its lock last.
    fn remove_everything(&self) {
        self.delete_discarded();
        for path in [
            self.derived_data(),
            self.apps(),
            self.root_record(),
            self.failed_log(),
            self.lock(),
        ] {
            let _ = remove_item(&path);
        }
    }

    fn is_unused(&self, max_age: Duration, counting_lock: bool) -> bool {
        let mut records = vec![self.root_record()];
        if counting_lock {
            records.push(self.lock());
        }
        let Some(last_built) = records.iter().find_map(|record| modification_date(record)) else {
            return true;
        };
        // A date in the future is as recent as now.
        let age = SystemTime::now()
            .duration_since(last_built)
            .unwrap_or_default();
        if age > max_age {
            return true;
        }
        let root = std::fs::read_to_string(self.root_record()).unwrap_or_default();
        !root.is_empty() && !Path::new(&root).exists()
    }
}
