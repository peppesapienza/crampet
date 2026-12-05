mod build;
mod process;
mod products;
mod sources;

use std::path::Path;

use super::DriverProducts;
use crate::test_support::write;

/// Lays out `folder` as `scripts/build-driver-products.sh` ships it, with empty bundles.
pub(crate) fn make_driver_products(folder: &Path) {
    write(folder, "CrampetDriver.xctestrun", "");
    for bundle in DriverProducts::BUNDLES {
        std::fs::create_dir_all(folder.join(bundle)).unwrap();
    }
}
